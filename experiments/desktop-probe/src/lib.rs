//! Standalone DesktopRoomie probe and X11 host.

#[macro_use]
pub mod diagnostics;

pub mod attention;
mod availability;
mod body_presentation;
mod cli;
mod clock;
mod control;
mod desktop;
pub mod direct;
mod draw;
mod flight;
mod geometry;
pub mod held;
mod interaction;
mod layer;
#[cfg(feature = "managed-supervisor-fixture")]
#[doc(hidden)]
pub mod managed_supervisor;
#[cfg(feature = "managed-supervisor-fixture")]
#[doc(hidden)]
pub mod managed_vulkan;
#[cfg(feature = "managed-supervisor-fixture")]
mod managed_vulkan_evidence;
mod movement;
mod reaction;
mod region;
mod runtime_movement;
pub mod settings;
#[cfg(feature = "managed-supervisor-fixture")]
use managed_vulkan_evidence::{Capture, Kind};
pub mod presentation;
mod x11;

use std::env;
use std::process;
use std::time::{Duration, Instant};

use diagnostics::{Fault, Kept};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::render::ConnectionExt as RenderExt;
use x11rb::protocol::shape::ConnectionExt as ShapeExt;
use x11rb::protocol::xproto::{GrabStatus, MapNotifyEvent, Rectangle, VisualClass};
use x11rb::protocol::Event;

use crate::body_presentation::{BodyPresentation, BodyProducer, FrameKind, FrameTiming};
#[cfg(test)]
use crate::cli::HELP;
use crate::cli::{parse_args, print_help, CliMode};
use crate::desktop::checked_probe_bounds;
use crate::geometry::{
    calculate_centered_origin, canvas_from_surface, Canvas, CanvasPoint, Point, Size,
};
use crate::interaction::{HostAction, InteractionManager, InteractionState, MenuOutcome};
use crate::layer::{Layer, LayerController, Mutation, ObservedLayer, Step};
#[cfg(feature = "managed-supervisor-fixture")]
use crate::managed_supervisor::{Fixture, ManagedSupervisor};
use crate::presentation::procedural::{Palette, ProceduralProducer};
use crate::presentation::synthetic::SyntheticProducer;
use crate::presentation::{ClientExtent, FrameProducer, HitRegion};
use crate::x11::control::{Acquisition, ControlWindow};
#[cfg(any(test, not(feature = "managed-supervisor-fixture")))]
use crate::x11::events::drain_events_bounded;
use crate::x11::menu::{MenuPopup, PopupInputGate};
use crate::x11::monitors::query_desktop_layout;
use crate::x11::pointer::{grab_pointer, CaptureOwner, PointerCaptureTracker};
use crate::x11::render::{CoverageCutover, FrameGeometry, Renderer};
use crate::x11::state::{LayerAtoms, LayerSupport, PropertyResult, RemoteLayerIssue};
use crate::x11::visual::find_alpha_visual;
use crate::x11::window::{ConfigureReconciliation, ManagedProbeWindow};

const CONFIRMATION_TIMEOUT: Duration = Duration::from_millis(150);

/// Runs the desktop probe CLI with the arguments after the executable name.
///
/// # Process termination
///
/// Control commands and fatal errors terminate the process with their CLI status
/// via [`std::process::exit`]. Help, successful diagnostics, and clean owner
/// shutdown return normally.
pub fn run_cli(args: impl IntoIterator<Item = impl AsRef<str>>) {
    let mode = match parse_args(args) {
        Ok(mode) => mode,
        Err(err) => {
            eprintln!("[ERROR] {}", err.0);
            process::exit(err.exit_code() as i32);
        }
    };
    let (diagnose, delay_secs, duration_secs, synthetic_animation) = match mode {
        CliMode::Help => {
            print_help();
            return;
        }
        mode @ (CliMode::Control(_) | CliMode::Send(_)) => {
            let (command, target) = match mode {
                CliMode::Control(cmd) => (cmd, None),
                CliMode::Send(n) => (control::Command::Send, Some(n)),
                _ => unreachable!(),
            };
            let exit = match x11::control::invoke(command, target) {
                Ok(outcome) => {
                    eprintln!("{}", outcome.diagnostic(command));
                    outcome.exit_code()
                }
                Err(error) => {
                    eprintln!("{command}: local transport/resource failure — {error}");
                    control::ExitCode::LocalFailure
                }
            };
            process::exit(exit as i32);
        }
        CliMode::Diagnose => (true, None, None, false),
        CliMode::Owner {
            delay_secs,
            duration_secs,
        } => (false, delay_secs, duration_secs, false),
        CliMode::SyntheticAnimation {
            delay_secs,
            duration_secs,
        } => (false, delay_secs, duration_secs, true),
    };

    println!("=== DesktopRoomie A00-M03.2: Desktop Probe ===");

    // Connect to X11 display session
    let (conn, screen_num) = match x11rb::connect(None) {
        Ok(res) => res,
        Err(err) => {
            eprintln!("\n[ERROR] Failed to connect to X11 display: {}", err);
            match env::var("DISPLAY") {
                Ok(val) if !val.is_empty() => {
                    eprintln!("  DISPLAY is set to '{}'.", val);
                    eprintln!("  Possible causes: X server is not running, DISPLAY is incorrect, or XAUTHORITY permissions failed.");
                }
                _ => {
                    eprintln!("  DISPLAY environment variable is not set or empty.");
                    eprintln!("  Ensure you are running within an active X11 graphical session.");
                }
            }
            process::exit(1);
        }
    };

    let setup = conn.setup();
    let screen = match setup.roots.get(screen_num) {
        Some(s) => s,
        None => {
            eprintln!("[ERROR] Invalid default screen number: {}", screen_num);
            process::exit(1);
        }
    };

    if diagnose {
        let atoms = match x11::monitors::LayoutAtoms::subscribe(&conn, screen.root) {
            Ok(atoms) => atoms,
            Err(error) => {
                eprintln!("[ERROR] Geometry subscription failed: {error}");
                process::exit(1);
            }
        };
        let layout = match query_desktop_layout(&conn, screen.root, &atoms, None) {
            Ok(layout) => layout,
            Err(error) => {
                eprintln!("[ERROR] Desktop geometry query failed: {error}");
                process::exit(1);
            }
        };

        run_diagnostics(&conn, screen, &layout);
        println!("\n[Result]");
        println!("  M01.1: X11 connection established; diagnostics completed.");
        return;
    }

    let exit = run_owner(
        &conn,
        screen,
        screen_num,
        delay_secs,
        duration_secs,
        synthetic_animation,
        None,
        #[cfg(feature = "managed-supervisor-fixture")]
        None,
    );
    if exit != control::ExitCode::Success {
        process::exit(exit as i32);
    }
    println!("  Probe exited cleanly.");
}

/// Explicit fixture-only Rust entry point for the managed owner. The CLI
/// continues to select only its existing CPU presentation modes.
#[cfg(feature = "managed-supervisor-fixture")]
#[doc(hidden)]
pub fn run_managed_fixture(
    fixture: Fixture<'_>,
    duration_secs: Option<u64>,
) -> Result<(), HostError> {
    let result = run_managed_owner(fixture, duration_secs, false);
    if let Some(exit) = result
        .owner_exit
        .filter(|exit| *exit != control::ExitCode::Success)
    {
        return Err(format!("Managed fixture owner exited with status {}", exit as i32).into());
    }
    result.host.and(result.reaping)
}

/// Explicit experimental native entry. Successful host cleanup alone is
/// insufficient: classification uses the accepted authorities and worker report.
#[cfg(feature = "managed-supervisor-fixture")]
#[doc(hidden)]
pub fn run_managed_vulkan(
    launch: managed_vulkan::NativeVulkanLaunch,
) -> Result<managed_vulkan::NativeSummary, managed_vulkan::NativeFailure> {
    let mut evidence = launch.evidence_mode().map(|_| Capture::new());
    let result = match launch.validate_before_owner() {
        Ok(()) => {
            let args = launch.worker_args();
            let literal = args.each_ref().map(String::as_str);
            let fixture = managed_supervisor::Launch {
                executable: launch.worker(),
                args: &literal,
                session: launch.session(),
                policy: roomie_worker_supervisor::machine::Policy::default(),
            };
            let duration = launch.duration_seconds();
            if evidence.is_some() {
                run_managed_owner_observed(fixture, duration, &mut evidence, false)
            } else {
                run_managed_owner(fixture, duration, launch.cpu_fallback())
            }
        }
        Err(error) => ManagedOwnerResult::failed(error.into()),
    };
    launch
        .classify(
            evidence,
            (result.initialization_rejection, result.worker_exit),
            result.host.err().map(|e| e.to_string()),
            result.reaping.err().map(|e| e.to_string()),
            result.observation,
        )
        .into_result()
}

#[cfg(feature = "managed-supervisor-fixture")]
struct ManagedOwnerResult {
    owner_exit: Option<control::ExitCode>,
    initialization_rejection: bool,
    worker_exit: Option<i32>,
    host: Result<(), HostError>,
    reaping: Result<(), HostError>,
    observation: managed_vulkan::OwnerObservation,
}

#[cfg(feature = "managed-supervisor-fixture")]
#[derive(Default)]
struct ManagedRetirement {
    supervisor: Option<ManagedSupervisor>,
    evidence: Option<Capture>,
    host_error: Option<HostError>,
    cpu_fallback_enabled: bool,
}

#[cfg(feature = "managed-supervisor-fixture")]
impl ManagedOwnerResult {
    fn failed(error: HostError) -> Self {
        Self {
            owner_exit: None,
            initialization_rejection: false,
            worker_exit: None,
            host: Err(error),
            reaping: Ok(()),
            observation: managed_vulkan::OwnerObservation::default(),
        }
    }
}

#[cfg(feature = "managed-supervisor-fixture")]
fn run_managed_owner(
    fixture: Fixture<'_>,
    duration_secs: Option<u64>,
    cpu_fallback_enabled: bool,
) -> ManagedOwnerResult {
    run_managed_owner_observed(fixture, duration_secs, &mut None, cpu_fallback_enabled)
}

#[cfg(feature = "managed-supervisor-fixture")]
fn run_managed_owner_observed(
    fixture: Fixture<'_>,
    duration_secs: Option<u64>,
    evidence: &mut Option<Capture>,
    cpu_fallback_enabled: bool,
) -> ManagedOwnerResult {
    let (conn, screen_num) = match x11rb::connect(None) {
        Ok(connection) => connection,
        Err(error) => return ManagedOwnerResult::failed(error.into()),
    };
    let Some(screen) = conn.setup().roots.get(screen_num) else {
        return ManagedOwnerResult::failed("Invalid default X11 screen".into());
    };
    let mut retired = ManagedRetirement {
        evidence: evidence.take(),
        cpu_fallback_enabled,
        ..ManagedRetirement::default()
    };
    let exit = run_owner(
        &conn,
        screen,
        screen_num,
        None,
        duration_secs,
        true,
        None,
        Some((fixture, &mut retired)),
    );
    let host = if exit == control::ExitCode::Success {
        Ok(())
    } else {
        Err(retired.host_error.take().unwrap_or_else(|| {
            format!("Managed fixture owner exited with status {}", exit as i32).into()
        }))
    };
    let mut result = finish_managed_owner_with(
        host,
        || drop(conn),
        || {
            let reaping = retired
                .supervisor
                .as_mut()
                .map_or(Ok(()), ManagedSupervisor::reap_after_host_cleanup);
            let observation = retired.supervisor.as_ref().map_or_else(
                managed_vulkan::OwnerObservation::default,
                managed_vulkan::OwnerObservation::of,
            );
            (reaping, observation)
        },
    );
    if let Some(managed) = &mut retired.supervisor {
        if managed.evidence.is_some() {
            result.initialization_rejection =
                managed_vulkan::unavailable_adapter(managed.diagnostic());
            result.worker_exit = managed.exit_code();
        }
        *evidence = managed.evidence.take();
    } else {
        *evidence = retired.evidence.take();
    }
    result.owner_exit = Some(exit);
    result
}

#[cfg(feature = "managed-supervisor-fixture")]
fn finish_managed_owner_with(
    host: Result<(), HostError>,
    destroy_connection: impl FnOnce(),
    reap: impl FnOnce() -> (Result<(), HostError>, managed_vulkan::OwnerObservation),
) -> ManagedOwnerResult {
    // Even a failed checked teardown cannot retain the X11 connection during
    // quiescent reaping. Both entries use this exact order on the owner thread.
    destroy_connection();
    let (reaping, observation) = reap();
    ManagedOwnerResult {
        owner_exit: None,
        initialization_rejection: false,
        worker_exit: None,
        host,
        reaping,
        observation,
    }
}

#[allow(clippy::too_many_arguments)]
fn run_owner(
    conn: &x11rb::rust_connection::RustConnection,
    screen: &x11rb::protocol::xproto::Screen,
    screen_num: usize,
    delay_secs: Option<u64>,
    duration_secs: Option<u64>,
    synthetic_animation: bool,
    mut direct: Option<direct::Launch<'_>>,
    #[cfg(feature = "managed-supervisor-fixture")] fixture: Option<(
        Fixture<'_>,
        &mut ManagedRetirement,
    )>,
) -> control::ExitCode {
    #[cfg(feature = "managed-supervisor-fixture")]
    let (mut fixture, mut retired) = fixture.unzip();
    let mut owner = match ControlWindow::create(conn, screen, screen_num) {
        Ok(owner) => owner,
        Err(error) => {
            loud!(Err, "[ERROR] Control endpoint creation failed: {error}");
            #[cfg(feature = "managed-supervisor-fixture")]
            if let Some(retired) = retired {
                retired.host_error = Some(error);
            }
            return control::ExitCode::LocalFailure;
        }
    };
    let mut body = None;
    let mut renderer = None;
    let mut runtime = None;
    let verify = |owner: &mut ControlWindow| {
        if let Some(delay) = delay_secs {
            loud!(Out, "[Startup Delay] Waiting {delay} second(s) before creating and mapping probe window...");
            owner.delay(conn, delay)?;
        }
        owner.verify_startup_ownership(conn)
    };
    let mut start = |owner: &mut ControlWindow,
                     mut presentation: Option<BodyPresentation<BodyProducer>>,
                     direct: Option<&mut direct::Launch<'_>>| {
        let (extent, timing) = match (&presentation, &direct) {
            (Some(presentation), None) => (presentation.initial_extent(), presentation.timing()),
            (None, Some(direct)) => (direct.extent, FrameTiming::new(None)),
            _ => unreachable!("one body source per owner"),
        };
        let runtime = runtime.insert(ProbeRuntime::with_presentation(extent, timing));
        runtime.animated_shape_limit = synthetic_animation.then(|| conn.maximum_request_bytes());
        #[cfg(feature = "managed-supervisor-fixture")]
        if let Some(fixture) = fixture.take() {
            let mut managed = ManagedSupervisor::spawn(fixture, Instant::now())?;
            runtime.cpu_fallback_enabled = retired
                .as_ref()
                .is_some_and(|retired| retired.cpu_fallback_enabled);
            managed.evidence = retired
                .as_deref_mut()
                .and_then(|retired| retired.evidence.take());
            runtime.managed = Some(managed);
        }
        start_body(
            conn,
            screen,
            screen_num,
            duration_secs,
            owner,
            &mut body,
            &mut renderer,
            runtime,
            presentation.as_mut(),
            direct,
        )
    };
    let startup = if let Some(direct) = &mut direct {
        owner_startup_with(
            &mut owner,
            |owner| owner.acquire(conn),
            verify,
            |owner| start(owner, None, Some(direct)),
        )
    } else {
        owner_presentation_startup_with(
            &mut owner,
            |owner| owner.acquire(conn),
            verify,
            || {
                Ok(if synthetic_animation {
                    BodyProducer::Synthetic(SyntheticProducer::new())
                } else {
                    BodyProducer::Procedural(ProceduralProducer::new(Palette::default()))
                })
            },
            |owner, presentation| start(owner, Some(presentation), None),
        )
    };
    let duplicate = matches!(startup, Ok(Acquisition::Duplicate));
    if duplicate {
        same!(
            Err,
            "[INSTANCE] Another owner exists on screen {screen_num}; refusing duplicate launch"
        );
    }
    let result = startup.map(|_| ());
    #[cfg(feature = "managed-supervisor-fixture")]
    let mut managed = runtime.as_mut().and_then(|runtime| runtime.managed.take());
    #[cfg(feature = "managed-supervisor-fixture")]
    let result = result.and(
        managed
            .as_mut()
            .map_or(Ok(()), |managed| managed.begin_shutdown(Instant::now())),
    );
    let outcome = finish_probe_with(result, || {
        let closing_popup = runtime
            .as_ref()
            .and_then(|runtime| runtime.menu.as_ref())
            .map(|popup| popup.window);
        let cleanup = owner_cleanup_with(
            &mut owner,
            |owner| {
                let closing = owner.closing(conn);
                x11::resource::cleanup_all([
                    Box::new(|| closing),
                    Box::new(|| {
                        let remote = owner.finish_remote(conn);
                        let incoming = owner.reply_while_closing(conn, closing_popup);
                        x11::resource::cleanup_all([Box::new(|| remote), Box::new(|| incoming)])
                    }),
                ])
            },
            || {
                let Some(runtime) = &mut runtime else {
                    return Ok(());
                };
                runtime.frame_timing.stop();
                abort_layer(&mut runtime.layers, "shutdown");
                runtime.correction = None;
                let cancellation = body.as_mut().map_or(Ok(()), |body| {
                    if direct.is_some() && runtime.body != BodyAvailability::Destroyed {
                        runtime.fence_visibility_input(conn, body)
                    } else {
                        runtime.cancel(conn, body, "shutdown")
                    }
                });
                body_cleanup_with(
                    cancellation,
                    || {
                        direct.as_mut().map_or(Ok(()), |direct| {
                            direct::call("shutdown", || direct.presenter.shutdown())
                        })
                    },
                    || {
                        renderer
                            .as_ref()
                            .map_or(Ok(()), |renderer| renderer.destroy(conn))
                    },
                    || body.as_ref().map_or(Ok(()), |body| body.destroy(conn)),
                )
            },
            |owner| owner.destroy(conn),
            || Ok(conn.flush()?),
        );
        if runtime
            .as_ref()
            .is_some_and(|runtime| runtime.pointer.is_grabbed())
        {
            same!(Err, "[ERROR] Pointer release remains unconfirmed; connection teardown is best effort only");
        }
        cleanup
    });
    let failed = outcome.is_err();
    #[cfg(feature = "managed-supervisor-fixture")]
    if let Some(retired) = retired {
        retired.supervisor = managed;
        retired.host_error = outcome.err();
        if retired.cpu_fallback_enabled {
            runtime
                .as_ref()
                .map_or(CpuFallback::NotSelected, |runtime| runtime.cpu_fallback)
                .log_final();
        }
    }
    if failed {
        control::ExitCode::LocalFailure
    } else if duplicate {
        control::ExitCode::DuplicateLaunch
    } else {
        control::ExitCode::Success
    }
}

/// Only a confirmed owner can enter the delay or construct a body.
fn owner_startup_with<T>(
    owner: &mut T,
    acquire: impl FnOnce(&mut T) -> Result<Acquisition, HostError>,
    delay: impl FnOnce(&mut T) -> Result<(), HostError>,
    body: impl FnOnce(&mut T) -> Result<(), HostError>,
) -> Result<Acquisition, HostError> {
    let outcome = acquire(owner)?;
    if outcome == Acquisition::Owned {
        delay(owner)?;
        body(owner)?;
    }
    Ok(outcome)
}

fn owner_presentation_startup_with<T, P>(
    owner: &mut T,
    acquire: impl FnOnce(&mut T) -> Result<Acquisition, HostError>,
    delay: impl FnOnce(&mut T) -> Result<(), HostError>,
    factory: impl FnOnce() -> Result<P, HostError>,
    body: impl FnOnce(&mut T, BodyPresentation<P>) -> Result<(), HostError>,
) -> Result<Acquisition, HostError>
where
    P: FrameProducer<Payload = Vec<u8>>,
    P::Error: Into<HostError>,
{
    owner_startup_with(owner, acquire, delay, |owner| {
        body(owner, BodyPresentation::new(factory()?)?)
    })
}

fn owner_cleanup_with<T>(
    owner: &mut T,
    closing: impl FnOnce(&mut T) -> Result<(), HostError>,
    body_cleanup: impl FnOnce() -> Result<(), HostError>,
    control_cleanup: impl FnOnce(&mut T) -> Result<(), HostError>,
    flush: impl FnOnce() -> Result<(), HostError>,
) -> Result<(), HostError> {
    // Evaluate Closing first, then continue ALL teardown obligations despite failures.
    let closing = closing(owner);
    x11::resource::cleanup_all([
        Box::new(|| closing),
        Box::new(body_cleanup),
        Box::new(|| control_cleanup(owner)),
        Box::new(flush),
    ])
}

fn body_cleanup_with(
    fence_and_release: Result<(), HostError>,
    stop_presenter: impl FnOnce() -> Result<(), HostError>,
    destroy_renderer: impl FnOnce() -> Result<(), HostError>,
    destroy_window: impl FnOnce() -> Result<(), HostError>,
) -> Result<(), HostError> {
    x11::resource::cleanup_all([
        Box::new(|| fence_and_release),
        Box::new(stop_presenter),
        Box::new(destroy_renderer),
        Box::new(destroy_window),
    ])
}

#[allow(clippy::too_many_arguments)]
fn start_body(
    conn: &x11rb::rust_connection::RustConnection,
    screen: &x11rb::protocol::xproto::Screen,
    screen_num: usize,
    duration_secs: Option<u64>,
    owner: &mut ControlWindow,
    body_resource: &mut Option<ManagedProbeWindow>,
    renderer_resource: &mut Option<Renderer>,
    runtime: &mut ProbeRuntime,
    mut presentation: Option<&mut BodyPresentation<BodyProducer>>,
    mut direct: Option<&mut direct::Launch<'_>>,
) -> Result<(), HostError> {
    let atoms = x11::monitors::LayoutAtoms::subscribe(conn, screen.root)?;
    let layout = if direct.is_some() {
        runtime.display.startup_layout(
            conn,
            owner,
            screen.root,
            &atoms,
            runtime.frames.initial_extent().size(),
        )?
    } else {
        query_desktop_layout(conn, screen.root, &atoms, None)?
    };
    let selected_monitor = layout
        .primary_monitor
        .as_ref()
        .expect("validated monitor")
        .name_atom;
    // M02.5 retains bounded dragging and adds interruption recovery.
    loud!(
        Out,
        "Mission M03.1: managed layers and mouse-only controls..."
    );

    // 1. Discover 32-bit alpha Render visual
    let alpha_vis = find_alpha_visual(conn)?;

    loud!(Out, "\n[Visual Selection]");
    loud!(
        Out,
        "  Discovered 32-bit ARGB visual: 0x{:x} (Render PictFormat: 0x{:x})",
        alpha_vis.visual_id,
        alpha_vis.pict_format
    );
    loud!(Out,
        "  Verified channel layout: ARGB (A: mask=0x{:x} shift={}, R: mask=0x{:x} shift={}, G: mask=0x{:x} shift={}, B: mask=0x{:x} shift={})",
        alpha_vis.alpha_mask,
        alpha_vis.alpha_shift,
        alpha_vis.red_mask,
        alpha_vis.red_shift,
        alpha_vis.green_mask,
        alpha_vis.green_shift,
        alpha_vis.blue_mask,
        alpha_vis.blue_shift,
    );

    // 2. Validate geometry & bounds
    let extent = runtime.frames.initial_extent();
    let body_size = extent.size();
    if direct
        .as_ref()
        .is_some_and(|launch| launch.preferences.is_some())
    {
        loud!(
            Err,
            "[SETTINGS] Startup canvas {body_size:?}, usable area {:?}",
            layout.usable_area()
        );
    }
    let valid_bounds = layout.policy.resting(body_size)?;
    let mut requested_origin = calculate_centered_origin(layout.usable_area(), body_size)?;
    runtime.preferences = direct
        .as_deref_mut()
        .and_then(|launch| launch.preferences.take());
    if let Some(p) = &runtime.preferences {
        let context =
            x11::monitors::destination::CallerDesktop::owner_read(conn, screen.root, &atoms)?;
        let position = context
            .ok()
            .filter(|c| c.frozen_destination() == layout.current_desktop)
            .and_then(|c| {
                settings::Position::new(&layout, c.count(), requested_origin, body_size.width)
            })
            .and_then(|local| p.restore(local));
        if let Some(point) = position {
            requested_origin = point
        } else {
            loud!(
                Err,
                "[SETTINGS] No compatible local origin, starting centered"
            )
        }
        loud!(
            Err,
            "[SETTINGS] Requested layer={:?} workspace={:?}",
            p.forced,
            p.workspace.map(|n| n + 1)
        );
    }

    if let Some(ref pm) = layout.primary_monitor {
        loud!(
            Out,
            "  Primary display: '{}' ({}x{} at +{}+{})",
            pm.name,
            pm.width,
            pm.height,
            pm.x,
            pm.y
        );
    }
    loud!(
        Out,
        "  Usable area on main screen (desktop {}): x={}, y={}, w={}, h={}",
        layout.current_desktop,
        layout.usable_area().x,
        layout.usable_area().y,
        layout.usable_area().width,
        layout.usable_area().height
    );
    loud!(Out, "  Valid origin bounds: {}", valid_bounds);
    if let Some(monitor) = &layout.primary_monitor {
        loud!(
            Out,
            "  Selected monitor identity: atom=0x{:x}, outputs={:?}",
            monitor.name_atom,
            monitor.outputs
        );
    }

    runtime.world = Some(world::World::new(requested_origin));
    // Save each successful resource immediately so all later failures reach ordered cleanup.
    if let Some(launch) = direct.as_ref() {
        direct::validate_extent(extent)?;
        *body_resource = Some(ManagedProbeWindow::create_unmapped(
            conn,
            screen.root,
            alpha_vis.visual_id,
            requested_origin,
            extent,
            launch.intent.semantics,
        )?);
    } else {
        let (body, map_sequence) = ManagedProbeWindow::create(
            conn,
            screen.root,
            alpha_vis.visual_id,
            requested_origin,
            extent,
        )?;
        *body_resource = Some(body);
        runtime.arm_map_input_sync(map_sequence);
    }
    let probe_window = body_resource.as_mut().unwrap();
    owner.publish_body(conn, probe_window.window)?;

    loud!(Out, "\n[Window Creation]");
    loud!(
        Out,
        "  Window created: ID=0x{:x}, initial configured geometry={}x{} at +{}+{}",
        probe_window.window,
        body_size.width,
        body_size.height,
        probe_window.x(),
        probe_window.y()
    );
    loud!(Out, "  Requested startup placement: {}", requested_origin);
    loud!(
        Out,
        "  Window properties: borderless (_MOTIF_WM_HINTS), managed, type=UTILITY"
    );
    loud!(
        Out,
        "  Input shape: empty until presentation and placement are verified"
    );
    loud!(
        Out,
        "  Awaiting MapNotify confirmation from window manager..."
    );

    if let Some(launch) = direct.as_deref_mut() {
        let now = Instant::now();
        let mut state = direct::DirectBody::new(extent, probe_window.window, launch.settings, now);
        let monitor = layout
            .primary_monitor
            .as_ref()
            .ok_or("Missing retained startup monitor")?;
        let refresh = x11::monitors::monitor_refresh(conn, screen.root, monitor)?;
        let period = state.configure_rate(refresh)?;
        runtime.frame_timing.rearm_direct(now, period)?;
        runtime.direct = Some(state);
        runtime.ground = launch.movement.ground();
        runtime.intent_options = launch.intent;
        if launch.intent.semantics {
            runtime.pet_stroke = Some(pet_gesture::PetStroke::new(body_size.width));
        }
        if autonomy_enabled(launch.intent, runtime.preferences.as_ref()) {
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(u64::from(probe_window.window), |t| t.as_nanos() as u64);
            runtime.brain.routine = Some(autonomy::QuietRoutine::new(seed));
        }
        runtime.movement_period = launch.movement.period();
        runtime.developer_input = launch.controller.take();
    } else {
        let renderer = renderer_resource.insert(Renderer::new(conn, probe_window.window, extent)?);
        runtime.present_frame(
            conn,
            probe_window,
            renderer,
            presentation.as_deref_mut().expect("CPU body presentation"),
            FrameKind::Initial,
            false,
        )?;
    }

    #[cfg(feature = "managed-supervisor-fixture")]
    if let Some(managed) = &mut runtime.managed {
        managed.record(Kind::Startup, None, None);
    }

    loud!(Out, "\n[Running Probe]");
    if let Some(sec) = duration_secs {
        loud!(
            Out,
            "  Probe running for {} seconds (or until closed)...",
            sec
        );
    } else if direct.is_some() {
        loud!(Out, "  Animated direct presentation. Left drag moves the body; right-click opens Above/Normal/Below/Dismiss/Quit.");
    } else if runtime.animated_shape_limit.is_some() {
        loud!(Out, "  Experimental CPU animation. Left drag moves the body; right-click opens Above/Normal/Below/Dismiss/Quit.");
    } else {
        loud!(Out,
            "  Left-click toggles body color; right-click opens Above/Normal/Below/Dismiss/Quit. Launch with --duration <SECONDS> for automatic termination."
        );
    }

    run_probe(
        conn,
        screen,
        duration_secs,
        &atoms,
        selected_monitor,
        probe_window,
        renderer_resource.as_ref(),
        runtime,
        presentation,
        direct.map(|launch| {
            (
                direct::NativeTarget {
                    display: launch.display,
                    screen: screen_num,
                    root: screen.root,
                    window: probe_window.window,
                    depth: 32,
                    visual: alpha_vis.visual_id,
                    extent,
                },
                &mut *launch.presenter as &mut dyn direct::Presenter,
            )
        }),
        owner,
        valid_bounds,
        layout,
        #[cfg(feature = "managed-supervisor-fixture")]
        alpha_vis,
    )
}

/// Cleanup always runs; a fatal host error retains diagnostic priority over cleanup failures.
fn finish_probe_with(
    result: Result<(), HostError>,
    cleanup: impl FnOnce() -> Result<(), HostError>,
) -> Result<(), HostError> {
    if let Err(error) = &result {
        kept!(
            Err,
            Kept::Class("[ERROR]", Fault::of(&**error)),
            "[ERROR] {error}"
        );
    }
    let cleanup_result = cleanup();
    result.and(cleanup_result)
}

type HostError = Box<dyn std::error::Error>;
const POINTER_CHECK_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BodyAvailability {
    AwaitingMap,
    Unavailable,
    Validating,
    Ready,
    Destroyed,
}

#[derive(Debug, PartialEq, Eq)]
enum SafetyDecision {
    NoChange,
    HoldConfirmed,
    Cancel,
    Chord,
}

#[derive(Clone, Copy)]
enum ButtonObservation {
    Held,
    Released,
    Chord,
}

#[derive(Default)]
struct GestureSafety {
    generation: u64,
    deadline: Option<Instant>,
    observation: Option<(u64, ButtonObservation, u64)>,
}
impl GestureSafety {
    fn acquired(&mut self, now: Instant) {
        self.generation = self.generation.wrapping_add(1);
        self.deadline = Some(now + POINTER_CHECK_INTERVAL);
        self.observation = None;
    }
    fn clear(&mut self) {
        self.deadline = None;
        self.observation = None;
    }
    fn observed(&mut self, pressed: bool, sequence: u64) {
        self.observation = Some((
            self.generation,
            if pressed {
                ButtonObservation::Held
            } else {
                ButtonObservation::Released
            },
            sequence,
        ));
        self.deadline = None;
    }
    fn observed_buttons(&mut self, button: u8, buttons: u16, preserve_chords: bool, sequence: u64) {
        let pressed = if button == 0 {
            buttons != 0
        } else {
            buttons & (1 << (button - 1)) != 0
        };
        self.observed(pressed, sequence);
        if preserve_chords && button != 0 && buttons & !(1 << (button - 1)) != 0 {
            self.observation = Some((self.generation, ButtonObservation::Chord, sequence));
        }
    }
    // Events with a last-processed request sequence below QueryPointer precede the
    // observation. Apply it before later events, or once the queue is empty.
    fn apply(&mut self, active: bool, now: Instant, next_sequence: Option<u64>) -> SafetyDecision {
        if self
            .observation
            .is_some_and(|(_, _, sequence)| next_sequence.is_some_and(|next| next < sequence))
        {
            return SafetyDecision::NoChange;
        }
        let Some((generation, observation, _)) = self.observation.take() else {
            return SafetyDecision::NoChange;
        };
        if !active || generation != self.generation {
            return SafetyDecision::NoChange;
        }
        match observation {
            ButtonObservation::Held => {
                self.deadline = Some(now + POINTER_CHECK_INTERVAL);
                SafetyDecision::HoldConfirmed
            }
            ButtonObservation::Released => {
                self.clear();
                SafetyDecision::Cancel
            }
            ButtonObservation::Chord => {
                self.clear();
                SafetyDecision::Chord
            }
        }
    }
}

/// Independent of body availability: lifecycle/placement events cannot reopen a fence.
#[derive(Default)]
struct InputFence {
    blocked: bool,
    empty_confirmed: bool,
    enabled_after: Option<u64>,
    // Fence-local safety only; no completed request/destination is retained.
    // An explicit command has its own correction budget. Late ordinary events
    // may restore already-safe input, but cannot repeat a Here correction.
    automatic_correction_blocked: bool,
}
impl InputFence {
    fn rejects(&self, event: &Event, body: u32, sequence: u64) -> bool {
        let directed = match event {
            Event::ButtonPress(e) | Event::ButtonRelease(e) => e.event == body,
            Event::MotionNotify(e) => e.event == body,
            Event::EnterNotify(e) | Event::LeaveNotify(e) => e.event == body,
            _ => false,
        };
        directed
            && (self.blocked
                || self
                    .enabled_after
                    .is_some_and(|boundary| sequence < boundary))
    }
}

struct AnimatedCoverage<'a, S, R> {
    input: &'a mut InputFence,
    pointer: &'a mut PointerCaptureTracker,
    maximum_request_bytes: usize,
    set_input: S,
    release: R,
}

impl<S, R> CoverageCutover for AnimatedCoverage<'_, S, R>
where
    S: FnMut(Vec<Rectangle>) -> Result<u64, HostError>,
    R: FnMut() -> Result<(), HostError>,
{
    fn maximum_request_bytes(&self) -> usize {
        self.maximum_request_bytes
    }

    fn block_input(&mut self) {
        self.input.blocked = true;
        self.input.empty_confirmed = false;
    }

    fn empty_and_release(&mut self) -> Result<(), HostError> {
        self.pointer.require_transition_release();
        (self.set_input)(Vec::new())?;
        self.input.empty_confirmed = true;
        self.pointer.release_with(&mut self.release)?;
        Ok(())
    }

    fn enable(&mut self, rectangles: Vec<Rectangle>) -> Result<u64, HostError> {
        self.input.empty_confirmed = false;
        (self.set_input)(rectangles)
    }

    #[cfg(feature = "managed-supervisor-fixture")]
    fn input_ready_for_admission(&self) -> bool {
        !self.input.blocked && self.input.enabled_after.is_some() && !self.pointer.is_grabbed()
    }
}

/// Supplied by fresh retained-monitor/layout and root-geometry validation, never
/// a MapNotify or the desired Ready state.
struct InputPlacement {
    selected_monitor: u32,
    observed_monitor: u32,
    geometry: crate::geometry::Rect,
    bounds: crate::geometry::ValidOriginBounds,
}

#[derive(Debug, Clone, Copy)]
struct Startup {
    deadline: Instant,
    layer: Option<control::Command>,
    workspace: Option<u32>,
}
impl Startup {
    fn new(p: &settings::Preferences, now: Instant) -> Option<Self> {
        (p.forced.is_some() || p.workspace.is_some()).then_some(Self {
            deadline: now + Duration::from_millis(4500),
            layer: p.forced,
            workspace: p.workspace,
        })
    }
    fn take_step(
        &mut self,
        now: Instant,
        current: Option<(u32, u32)>,
    ) -> Option<control::ActiveOperation> {
        if now >= self.deadline {
            return None;
        }
        let (command, target) = if let Some(cmd) = self.layer.take() {
            (cmd, control::NO_DESTINATION)
        } else {
            let target = self.workspace.take()?;
            match current {
                Some((n, count)) if target < count && n != target => {
                    (control::Command::Send, target)
                }
                Some((n, count)) if target < count && n == target => return None,
                _ => {
                    loud!(
                        Err,
                        "[SETTINGS] Saved workspace unavailable, retaining local placement"
                    );
                    return None;
                }
            }
        };
        let mut op =
            control::ActiveOperation::begin(control::Origin::Startup, command, target, now);
        op.start();
        op.deadline = op.deadline.min(self.deadline);
        Some(op)
    }
}

fn autonomy_enabled(
    intent: direct::IntentOptions,
    preferences: Option<&settings::Preferences>,
) -> bool {
    intent.semantics
        && !intent.stdin
        && preferences.is_some_and(settings::Preferences::autonomy_enabled)
}

struct ProbeRuntime {
    /// Where she is. Set once at start-up, before the window exists.
    world: Option<world::World>,
    /// A correction of the owner ended unproven, so its notification may still
    /// come. The next successful request clears it.
    late_correction: bool,
    preferences: Option<settings::Preferences>,
    startup: Option<Startup>,
    paused: bool,
    drag_save: Option<Point>,
    display: availability::Display,
    frames: FrameGeometry,
    direct: Option<direct::DirectBody>,
    ground: Option<movement::GroundMovement>,
    carry: held::Carry,
    movement_owner: runtime_movement::MovementOwner,
    throw: Option<runtime_flight::Throw>,
    flight: Option<runtime_flight::ActiveFlight>,
    /// A throw left her last placement and none has been confirmed since, so
    /// quitting saves nothing. Set at launch. Only `placed` clears it: where
    /// she is, or what moved her there, never does.
    unplaced: bool,
    intent: Option<intentional::Intentional>,
    /// The only cursor sample of attention, from its query until a frame has
    /// been returned. This keeps it to one query for each drawn frame.
    cached_cursor: Option<attention::CursorSample>,
    pet_stroke: Option<pet_gesture::PetStroke>,
    /// The hand on her during a sustained Pet, until it is over.
    contact: Option<contact::Contact>,
    /// A stroke that waits: active routine Walk ID, its outstanding step number,
    /// and where she was stroked.
    pending_pet: Option<((u64, u64), direct::TouchRegion)>,
    left_click: Option<runtime_input::LeftClick>,
    /// What she chooses. Only its routine is optional.
    brain: brain::Brain,
    intent_options: direct::IntentOptions,
    movement_period: Duration,
    developer_input: Option<developer_input::Controller>,
    frame_timing: FrameTiming,
    animated_shape_limit: Option<usize>,
    interaction: InteractionManager,
    pointer: PointerCaptureTracker,
    pending_move: Option<Point>,
    final_target: Option<Point>,
    confirmation_deadline: Option<Instant>,
    safety: GestureSafety,
    body: BodyAvailability,
    correction: Option<(Point, Instant)>,
    menu: Option<MenuPopup>,
    menu_generation: u64,
    layers: LayerController,
    input_fence: InputFence,
    pending_map_input: Option<u64>,
    #[cfg(feature = "managed-supervisor-fixture")]
    managed: Option<ManagedSupervisor>,
    #[cfg(feature = "managed-supervisor-fixture")]
    cpu_fallback_enabled: bool,
    #[cfg(feature = "managed-supervisor-fixture")]
    cpu_fallback: CpuFallback,
}

#[cfg(feature = "managed-supervisor-fixture")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CpuFallback {
    NotSelected,
    Selected {
        session: u64,
        reason: roomie_worker_supervisor::machine::Failure,
    },
    Committed {
        session: u64,
        reason: roomie_worker_supervisor::machine::Failure,
    },
}

#[cfg(feature = "managed-supervisor-fixture")]
impl CpuFallback {
    fn selected(self) -> bool {
        self != Self::NotSelected
    }

    fn log_final(self) {
        match self {
            Self::NotSelected => eprintln!("[MANAGED] CPU fallback final: not selected"),
            Self::Selected { session, reason } => eprintln!(
                "[MANAGED] CPU fallback final: selected without a scheduled CPU commit, session={session}, reason={reason:?}"
            ),
            Self::Committed { session, reason } => eprintln!(
                "[MANAGED] CPU fallback final: scheduled CPU commit observed, session={session}, reason={reason:?}"
            ),
        }
    }
}

/// Read-only host facts disjoint from the frame, input fence and capture
/// borrowed by the checked publication transaction.
struct FrameHostState<'a> {
    body: &'a BodyAvailability,
    layers: &'a LayerController,
    interaction: &'a InteractionManager,
    menu: &'a Option<MenuPopup>,
    pending_move: &'a Option<Point>,
    final_target: &'a Option<Point>,
    confirmation_deadline: &'a Option<Instant>,
    correction: &'a Option<(Point, Instant)>,
    safety: &'a GestureSafety,
}

#[cfg(feature = "managed-supervisor-fixture")]
type FinalFrameAdmission<'a> =
    dyn FnMut(&FrameGeometry, Option<&dyn CoverageCutover>) -> Result<bool, HostError> + 'a;

#[cfg(feature = "managed-supervisor-fixture")]
fn look_ahead<T>(
    buffered: &mut Option<T>,
    peek: &mut impl FnMut() -> Result<Option<T>, HostError>,
) -> Result<bool, HostError> {
    if buffered.is_none() {
        *buffered = peek()?;
    }
    Ok(buffered.is_none())
}

impl FrameHostState<'_> {
    fn interaction_settled(&self) -> bool {
        self.menu.is_none()
            && matches!(
                self.interaction.state(),
                InteractionState::Idle | InteractionState::SuppressedUntilRelease { .. }
            )
            && self.pending_move.is_none()
            && self.final_target.is_none()
            && self.confirmation_deadline.is_none()
            && self.correction.is_none()
            && self.safety.deadline.is_none()
            && self.safety.observation.is_none()
    }

    fn permits_frame(&self, owner_busy: bool, movement_settled: bool) -> bool {
        !owner_busy
            && self.layers.pending().is_none()
            && *self.body == BodyAvailability::Ready
            && self.interaction_settled()
            && movement_settled
    }

    fn deadline(&self, duration: Option<Instant>) -> Option<Instant> {
        [
            duration,
            *self.confirmation_deadline,
            self.correction.map(|(_, deadline)| deadline),
            self.safety.deadline,
            self.layers.deadline(),
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

macro_rules! frame_host_state {
    ($runtime:ident) => {
        FrameHostState {
            body: &$runtime.body,
            layers: &$runtime.layers,
            interaction: &$runtime.interaction,
            menu: &$runtime.menu,
            pending_move: &$runtime.pending_move,
            final_target: &$runtime.final_target,
            confirmation_deadline: &$runtime.confirmation_deadline,
            correction: &$runtime.correction,
            safety: &$runtime.safety,
        }
    };
}

mod autonomy;
mod brain;
mod contact;
mod developer_input;
mod intentional;
mod overlay;
mod pet_gesture;
mod runtime_flight;
mod runtime_input;
mod runtime_presentation;
mod touch;
mod transition;
mod world;

impl ProbeRuntime {
    /// She starts where [`tests::test_window`] is.
    #[cfg(test)]
    fn new() -> Self {
        Self::with_presentation(Renderer::initial_extent(), FrameTiming::new(None))
            .placed_at(tests::TEST_ORIGIN)
    }

    /// A fixture says where she starts, as start-up does.
    #[cfg(test)]
    fn placed_at(mut self, start: Point) -> Self {
        self.world = Some(world::World::new(start));
        self
    }

    fn with_presentation(extent: ClientExtent, frame_timing: FrameTiming) -> Self {
        Self {
            world: None,
            late_correction: false,
            preferences: None,
            startup: None,
            paused: false,
            drag_save: None,
            frames: FrameGeometry::new(extent),
            display: Default::default(),
            direct: None,
            ground: None,
            carry: held::Carry::default(),
            movement_owner: runtime_movement::MovementOwner::None,
            throw: None,
            flight: None,
            unplaced: false,
            intent: None,
            cached_cursor: None,
            pet_stroke: None,
            contact: None,
            pending_pet: None,
            left_click: None,
            brain: brain::Brain::default(),
            intent_options: direct::IntentOptions::default(),
            movement_period: movement::MovementSettings::default().period(),
            developer_input: None,
            frame_timing,
            animated_shape_limit: None,
            interaction: InteractionManager::new(),
            pointer: PointerCaptureTracker::new(),
            pending_move: None,
            final_target: None,
            confirmation_deadline: None,
            safety: GestureSafety::default(),
            body: BodyAvailability::AwaitingMap,
            correction: None,
            menu: None,
            menu_generation: 0,
            layers: LayerController::default(),
            input_fence: InputFence::default(),
            pending_map_input: None,
            #[cfg(feature = "managed-supervisor-fixture")]
            managed: None,
            #[cfg(feature = "managed-supervisor-fixture")]
            cpu_fallback_enabled: false,
            #[cfg(feature = "managed-supervisor-fixture")]
            cpu_fallback: CpuFallback::NotSelected,
        }
    }

    /// One allowance per deliberate mapping request, never rearmed by notifications.
    /// A future restoration can arm a new full sequence, but must still use the
    /// readiness-checked visibility restore path while input is fenced.
    fn arm_map_input_sync(&mut self, map_sequence: u64) {
        self.pending_map_input = Some(map_sequence);
    }

    fn map_input_pending_for(&self, event: &MapNotifyEvent, body: u32, sequence: u64) -> bool {
        !self.input_fence.blocked && self.genuine_pending_map(event, body, sequence)
    }

    fn genuine_pending_map(&self, event: &MapNotifyEvent, body: u32, sequence: u64) -> bool {
        event.window == body
            && event.event == body
            && event.response_type & 0x80 == 0
            && !event.override_redirect
            && self
                .pending_map_input
                .is_some_and(|after| sequence >= after)
    }

    fn synchronize_map_input_with(
        &mut self,
        event: &MapNotifyEvent,
        body: u32,
        sequence: u64,
        restore: impl FnOnce(&Self) -> Result<u64, HostError>,
    ) -> Result<(), HostError> {
        if !self.map_input_pending_for(event, body, sequence) {
            return Ok(());
        }
        // Consume before sending: a failed check is fatal, not permission to retry
        // on duplicate notifications. Only success establishes the freshness gate.
        self.pending_map_input = None;
        self.input_fence.enabled_after = None;
        let sequence = restore(self)?;
        self.input_fence.enabled_after = Some(sequence);
        Ok(())
    }

    /// Called after a genuine map has passed live visibility and placement checks.
    fn synchronize_placed_map_input_with(
        &mut self,
        event: &MapNotifyEvent,
        window: &ManagedProbeWindow,
        sequence: u64,
        restore: impl FnOnce(&HitRegion) -> Result<u64, HostError>,
    ) -> Result<(), HostError> {
        if self.body != BodyAvailability::Ready
            || !self.input_obligations_settled()
            || !window.in_flight_moves.is_empty()
        {
            return Ok(());
        }
        self.synchronize_map_input_with(event, window.window, sequence, |runtime| {
            restore(runtime.require_body_region()?)
        })
    }

    /// Show rejects pending local correction before entering this checked fence.
    fn fence_visibility_input(
        &mut self,
        conn: &impl Connection,
        window: &mut ManagedProbeWindow,
    ) -> Result<(), HostError> {
        let timing = self.interrupt_frame_eligibility(Instant::now());
        let body = window.window;
        self.fence_visibility_input_with(
            window,
            || x11::shape::empty_body_input_shape(conn, body),
            |_, _| x11::pointer::ungrab_pointer(conn, x11rb::CURRENT_TIME),
            |popup| popup.destroy(conn),
        )
        .and(timing)
    }

    #[allow(dead_code)]
    fn fence_visibility_input_with(
        &mut self,
        window: &mut ManagedProbeWindow,
        empty: impl FnOnce() -> Result<u64, HostError>,
        release: impl FnOnce(&Self, &ManagedProbeWindow) -> Result<(), HostError>,
        destroy: impl FnOnce(&MenuPopup) -> Result<(), HostError>,
    ) -> Result<(), HostError> {
        self.forget_click();
        let interruption = self.interrupt_intent("input fenced");
        self.leave_view();
        self.ground_evaluation_needed();
        self.input_fence.blocked = true;
        self.input_fence.empty_confirmed = false;
        self.pending_map_input = None; // stale startup MapNotify cannot enable a remap
        let empty = empty();
        self.input_fence.empty_confirmed = empty.is_ok();
        let revoke = self
            .direct
            .as_mut()
            .map_or(Ok(()), direct::DirectBody::revoke_application);
        // Mandatory cleanup proceeds even if the native fence failed. Such failure
        // never grants dispatch eligibility or permits logical input to resume.
        self.menu_generation = self.menu_generation.wrapping_add(1);
        self.correction = None;
        if self.body != BodyAvailability::Destroyed {
            self.body = BodyAvailability::Unavailable;
        }
        self.pointer.require_transition_release();
        self.cancel_with(window, |_| Ok(()))?;
        let checked_release = release(self, window);
        let release = self.pointer.release_with(|| checked_release).map(|_| ());
        let cleanup = self.menu.as_ref().map_or(Ok(()), destroy);
        if cleanup.is_ok() {
            self.menu = None;
        }
        let mut primary = None;
        for (step, result) in [
            ("empty input SHAPE", empty.map(|_| ())),
            ("pointer release", release),
            ("popup cleanup", cleanup),
            ("direct sample revocation", revoke),
            ("intentional action interruption", interruption),
        ] {
            if let Err(error) = result {
                kept!(
                    Err,
                    Kept::Fence(step, Fault::of(&*error)),
                    "[INPUT FENCE] {step}: {error}"
                );
                if primary.is_none() {
                    primary = Some(error);
                }
            }
        }
        if let Some(error) = primary {
            return Err(error);
        }
        if !self.visibility_dispatch_eligible() {
            return Err("Visibility input obligations remain unresolved".into());
        }
        Ok(())
    }

    #[allow(dead_code)]
    fn visibility_dispatch_eligible(&self) -> bool {
        self.input_fence.blocked
            && self.input_fence.empty_confirmed
            && self.input_obligations_settled()
            && self.body != BodyAvailability::Destroyed
    }

    #[allow(dead_code)]
    fn restore_visibility_input(
        &mut self,
        conn: &impl Connection,
        window: &ManagedProbeWindow,
        snapshot: &x11::visibility::VisibilitySnapshot,
        placement: &InputPlacement,
    ) -> Result<(), HostError> {
        let direct = self.direct.is_some();
        self.restore_visibility_input_with(window, snapshot.evidence, placement, |region| {
            restore_body_region(conn, window.window, region, direct)
        })
    }

    #[allow(dead_code)]
    fn restore_visibility_input_with(
        &mut self,
        window: &ManagedProbeWindow,
        evidence: control::VisibilityEvidence,
        placement: &InputPlacement,
        restore: impl FnOnce(&HitRegion) -> Result<u64, HostError>,
    ) -> Result<(), HostError> {
        let extent = self.require_body_region()?.extent();
        if !self.visibility_dispatch_eligible()
            || self.body != BodyAvailability::Ready
            || control::classify(evidence).visibility != control::Visibility::NotMinimizedHere
            || placement.selected_monitor == 0
            || placement.selected_monitor != placement.observed_monitor
            || placement.geometry.size() != extent.size()
            || placement.geometry.origin() != window.confirmed_origin()
            || !placement.bounds.contains(placement.geometry.origin())
            || !window.in_flight_moves.is_empty()
        {
            return Err("Body input restoration requires fresh local visibility and validated retained-monitor placement with settled obligations".into());
        }
        // A failed check can mean the server applied the shape: retain logical
        // blocking and invalidate empty-fence proof until explicitly fenced again.
        self.input_fence.empty_confirmed = false;
        let sequence = restore(self.require_body_region()?)?;
        self.input_fence.enabled_after = Some(sequence);
        self.pending_map_input = None; // checked restoration supplies the post-map input region
        self.input_fence.blocked = false;
        self.input_fence.automatic_correction_blocked = false;
        if let Some(direct) = self.direct.as_mut() {
            if !self.display.redrawn {
                direct.request_redraw(Instant::now());
            }
        }
        Ok(())
    }

    fn cancel_with(
        &mut self,
        window: &mut ManagedProbeWindow,
        release: impl FnOnce(&mut PointerCaptureTracker) -> Result<(), HostError>,
    ) -> Result<(), HostError> {
        self.forget_click();
        self.forget_hand();
        self.invalidate_routine();
        self.throw = None;
        let flight = self.end_flight(window, "cancelled");
        let interruption = if self.carry.active()
            || self
                .intent
                .as_ref()
                .is_some_and(intentional::Intentional::grip_active)
        {
            self.carry.abort();
            self.reset_intent_standing("held cancelled")
        } else if self.movement_owner == runtime_movement::MovementOwner::Directed {
            self.interrupt_intent("movement retired")
        } else {
            Ok(())
        };
        self.safety.clear();
        self.interaction.cancel(x11rb::CURRENT_TIME);
        self.retire_ordinary_movement(window);
        if let Some(ground) = &mut self.ground {
            ground.retire_fall();
        }
        release(&mut self.pointer).and(flight).and(interruption)
    }

    fn cancel(
        &mut self,
        conn: &impl Connection,
        window: &mut ManagedProbeWindow,
        reason: &str,
    ) -> Result<(), HostError> {
        if self.interaction.has_left_gesture() || self.pointer.is_grabbed() {
            kept!(
                Out,
                Kept::Cancelled(reason),
                "[INPUT] Cancelling gesture: {reason}"
            );
        }
        self.cancel_at(conn, window, x11rb::CURRENT_TIME)
    }
    fn cancel_at(
        &mut self,
        conn: &impl Connection,
        window: &mut ManagedProbeWindow,
        time: u32,
    ) -> Result<(), HostError> {
        self.cancel_menu_with(
            window,
            |pointer| pointer.release_if_held(conn, time).map(|_| ()),
            |popup| popup.destroy(conn),
        )
    }
    fn cancel_menu_with(
        &mut self,
        window: &mut ManagedProbeWindow,
        release: impl FnOnce(&mut PointerCaptureTracker) -> Result<(), HostError>,
        destroy: impl FnOnce(&MenuPopup) -> Result<(), HostError>,
    ) -> Result<(), HostError> {
        let release = self.cancel_with(window, release);
        // Even failed release must not skip popup cleanup. Retain resources on failure.
        cleanup_menu_with(&mut self.menu, release, destroy)
    }
    /// The selecting popup's obligations must be settled before dispatch. Later
    /// pointer ownership is deliberately absent from the layer controller.
    fn complete_menu_with(
        &mut self,
        window: &mut ManagedProbeWindow,
        outcome: MenuOutcome,
        release: impl FnOnce(&mut PointerCaptureTracker) -> Result<(), HostError>,
        destroy: impl FnOnce(&MenuPopup) -> Result<(), HostError>,
        dispatch: impl FnOnce(&mut LayerController, Layer) -> Result<(), HostError>,
    ) -> Result<bool, HostError> {
        self.cancel_menu_with(window, release, destroy)?;
        if self.input_fence.blocked || self.pointer.is_grabbed() || self.menu.is_some() {
            return Err("Menu obligations remain before action dispatch".into());
        }
        match outcome {
            MenuOutcome::Semantic(_) => {}
            MenuOutcome::Dismiss => same!(Out, "[MENU] Dismissed"),
            MenuOutcome::Quit => {
                same!(Out, "[MENU] Quit selected");
                abort_layer(&mut self.layers, "Quit");
                return Ok(true);
            }
            MenuOutcome::SetLayer(target) => {
                if self.body != BodyAvailability::Ready {
                    loud!(
                        Err,
                        "[LAYER] Request {target:?} rejected: body placement is not ready"
                    );
                } else {
                    self.interrupt_intent("menu layer requested")?;
                    dispatch(&mut self.layers, target)?;
                }
            }
        }
        Ok(false)
    }
    fn open_menu(
        &mut self,
        conn: &impl Connection,
        screen: &x11rb::protocol::xproto::Screen,
        window: &mut ManagedProbeWindow,
        area: crate::geometry::Rect,
        anchor: Point,
        time: u32,
    ) -> Result<(), HostError> {
        if self.input_fence.blocked || self.pointer.is_grabbed() || self.menu.is_some() {
            return Err("Cannot open popup with an existing capture/resource owner".into());
        }
        self.menu_generation = self.menu_generation.wrapping_add(1);
        let semantic = self
            .intent
            .as_ref()
            .map_or([None; 2], intentional::Intentional::menu_items);
        let Some(popup) = MenuPopup::create(
            conn,
            screen,
            area,
            anchor,
            self.menu_generation,
            semantic,
            self.preferences.as_ref().map(|_| self.paused),
        )?
        else {
            return Ok(());
        };
        let popup_window = popup.window;
        let status =
            self.acquire_menu_with(popup, anchor, || grab_pointer(conn, popup_window, time))?;
        if status != GrabStatus::SUCCESS {
            kept!(
                Err,
                Kept::MenuCaptureDenied(status),
                "[WARN] Menu pointer capture denied: {status:?}"
            );
            return self.cancel(conn, window, "menu acquisition denied");
        }
        let popup = self.menu.as_mut().unwrap();
        popup.paint(conn, self.interaction.state())?;
        kept!(
            Out,
            Kept::MenuOpened,
            "[MENU] Opened popup 0x{popup_window:x}"
        );
        Ok(())
    }
    fn acquire_menu_with(
        &mut self,
        popup: MenuPopup,
        anchor: Point,
        acquire: impl FnOnce() -> Result<(GrabStatus, u64), HostError>,
    ) -> Result<GrabStatus, HostError> {
        if self.menu.is_some() || self.pointer.is_grabbed() {
            return Err("Cannot acquire a second popup/capture owner".into());
        }
        let owner = CaptureOwner::Menu {
            window: popup.window,
            generation: popup.input.generation,
        };
        self.menu = Some(popup);
        let (status, sequence) = self.pointer.acquire_with(owner, acquire)?;
        if status == GrabStatus::SUCCESS {
            let popup = self.menu.as_mut().unwrap();
            popup.input.acquisition_sequence = sequence;
            self.interaction.menu_acquired(popup.hit(anchor, true));
        }
        Ok(status)
    }
    fn stop_frame_timing(&mut self) {
        if self.direct.is_some() {
            if let Err(error) = self.frame_timing.update_eligibility(Instant::now(), false) {
                loud!(Err, "[DIRECT] Final active time: {error}");
            }
        }
        self.frame_timing.stop();
    }

    fn unavailable(&mut self, destroyed: bool) {
        self.forget_click();
        abort_layer(&mut self.layers, "body unavailable");
        self.body = if destroyed {
            self.stop_frame_timing();
            self.frames.invalidate();
            if let Some(direct) = &mut self.direct {
                direct.invalidate();
            }
            self.pending_map_input = None;
            self.input_fence.blocked = true;
            BodyAvailability::Destroyed
        } else {
            BodyAvailability::Unavailable
        };
        self.correction = None;
    }
    fn flush_move(
        &mut self,
        conn: &impl Connection,
        window: &mut ManagedProbeWindow,
    ) -> Result<(), HostError> {
        self.flush_move_with(window, |window, target| {
            window.configure_position(conn, target)
        })
    }
    fn flush_move_with(
        &mut self,
        window: &mut ManagedProbeWindow,
        send: impl FnOnce(&mut ManagedProbeWindow, Point) -> Result<(), HostError>,
    ) -> Result<(), HostError> {
        if let Some(target) = self.pending_move.take() {
            if target != window.requested_origin() {
                self.move_window(window, target, send)?;
                if self.carry.active() {
                    self.carry.trace_request(target);
                }
                self.confirmation_deadline = Some(Instant::now() + CONFIRMATION_TIMEOUT);
            }
        }
        Ok(())
    }
    fn committed_size(&self) -> Result<Size, HostError> {
        self.direct.as_ref().map_or_else(
            || Ok(self.frames.require_committed()?.metadata.extent().size()),
            |direct| Ok(direct.extent.size()),
        )
    }

    fn body_region(&self) -> Option<&HitRegion> {
        match &self.direct {
            Some(direct) => direct.region(),
            None => self
                .frames
                .committed()
                .map(|frame| frame.metadata.hit_region()),
        }
    }

    fn require_body_region(&self) -> Result<&HitRegion, HostError> {
        self.body_region()
            .ok_or_else(|| "Body has no valid coverage".into())
    }

    fn direct_startup_ready(&self, window: &ManagedProbeWindow) -> bool {
        self.direct.as_ref().is_some_and(|direct| direct.presented)
            && self.body_input_ready()
            && self.input_obligations_settled()
            && self.layers.pending().is_none()
            && window.in_flight_moves.is_empty()
    }

    fn direct_service_at(
        &self,
        window: &ManagedProbeWindow,
        owner_busy: bool,
        now: Instant,
    ) -> Option<Instant> {
        let direct = self.direct.as_ref()?;
        if self.display.blocked()
            || direct.retiring()
            || owner_busy
            || self.layers.pending().is_some()
        {
            return None;
        }
        if self.body == BodyAvailability::AwaitingMap && direct.startup_sample_deadline.is_some() {
            return (self.input_obligations_settled() && window.in_flight_moves.is_empty())
                .then(|| direct.poll_at(now).unwrap_or(now));
        }
        // Due capture safety and movement confirmation retain owner-deadline
        // precedence, including when there is already an alpha sample to apply.
        if !self.direct_interaction_admitted(window, owner_busy, false)
            || [self.safety.deadline, self.confirmation_deadline]
                .into_iter()
                .flatten()
                .any(|deadline| now >= deadline)
        {
            return None;
        }
        direct
            .poll_at(now)
            .into_iter()
            .chain(direct.redraw_at())
            .chain(direct.recurring_at(self.frame_timing.deadline()))
            .min()
    }

    fn body_input_ready(&self) -> bool {
        !self.display.blocked()
            && !self.input_fence.blocked
            && self.body == BodyAvailability::Ready
            && self.input_fence.enabled_after.is_some()
            && self.body_region().is_some()
    }

    fn accepts_input(&self) -> bool {
        if self.placement_closes_input() {
            return false;
        }
        self.startup.is_none()
            && self.body_input_ready()
            && self.direct.as_ref().is_none_or(|direct| direct.presented)
            && self.menu.is_none()
            && !matches!(self.pointer.owner(), Some(CaptureOwner::Menu { .. }))
    }

    fn body_hit(&self, at: CanvasPoint) -> bool {
        self.accepts_input()
            && self
                .body_region()
                .is_some_and(|region| region.contains(at.point()))
    }

    /// The same for a place on the desktop. `shown` is where the window is, and
    /// not where a step on its way will take her: the hand is on her picture.
    fn body_hit_from_desktop(&self, place: Point, shown: Point) -> bool {
        self.committed_size().is_ok_and(|size| {
            let canvas = Canvas {
                origin: shown,
                size,
            };
            canvas
                .point_from_desktop(place)
                .is_some_and(|at| self.body_hit(at))
        })
    }

    fn rejects_body_event(&self, event: &Event, body: u32, sequence: u64) -> bool {
        if !self.input_fence.rejects(event, body, sequence) {
            return false;
        }
        // A fence forbids actions from this gesture, but a fresh genuine
        // matching release can still settle an existing body pointer owner.
        !matches!(event, Event::ButtonRelease(ev)
        if ev.event == body
            && ev.response_type & 0x80 == 0
            && self.input_fence.enabled_after.is_none_or(|after| sequence >= after)
            && self.interaction.accepts_gesture_time(ev.time)
            && match self.pointer.owner() {
                Some(CaptureOwner::BodyLeft) => ev.detail == 1,
                Some(CaptureOwner::OpeningRight) => true,
                _ => false,
            })
    }

    fn cancel_interrupted_left_release_with(
        &mut self,
        window: &mut ManagedProbeWindow,
        time: u32,
        release: impl FnOnce(&mut PointerCaptureTracker) -> Result<(), HostError>,
    ) -> Result<(), HostError> {
        if !self.body_input_ready()
            && (self.interaction.has_left_gesture()
                || self.pointer.owner() == Some(CaptureOwner::BodyLeft))
            && self.interaction.accepts_gesture_time(time)
        {
            self.cancel_with(window, release)?;
        }
        Ok(())
    }

    fn input_obligations_settled(&self) -> bool {
        !self.pointer.is_grabbed() && frame_host_state!(self).interaction_settled()
    }

    fn native_unavailable(
        &mut self,
        conn: &impl Connection,
        window: &mut ManagedProbeWindow,
    ) -> Result<(), HostError> {
        abort_layer(&mut self.layers, "body unavailable");
        self.fence_unavailable_input(conn, window)
    }

    fn fence_unavailable_input(
        &mut self,
        conn: &impl Connection,
        window: &mut ManagedProbeWindow,
    ) -> Result<(), HostError> {
        let timing = self.interrupt_frame_eligibility(Instant::now());
        if self.body != BodyAvailability::Unavailable {
            self.ground_evaluation_needed();
        }
        let interruption = self.interrupt_intent("body unavailable");
        self.leave_view();
        self.body = BodyAvailability::Unavailable;
        self.correction = None;
        let safety = if self.input_fence.blocked {
            self.cancel(conn, window, "body unavailable")
        } else {
            self.fence_visibility_input(conn, window)
        };
        safety.and(timing).and(interruption)
    }

    fn invalidate_frame_and_fence(
        &mut self,
        conn: &impl Connection,
        window: &mut ManagedProbeWindow,
    ) {
        self.invalidate_frame_and_fence_with(|runtime| {
            runtime.fence_visibility_input(conn, window)
        });
    }

    fn invalidate_frame_and_fence_with(
        &mut self,
        fence: impl FnOnce(&mut Self) -> Result<(), HostError>,
    ) {
        self.frames.invalidate();
        if let Some(direct) = &mut self.direct {
            direct.invalidate();
        }
        self.input_fence.blocked = true;
        self.stop_frame_timing();
        if let Err(cleanup) = fence(self) {
            failed!(Err, "[INPUT] Frame authority safety cleanup", &cleanup);
        }
    }

    #[cfg(test)]
    fn test_presented() -> Self {
        let mut runtime = Self::new();
        runtime.frames.commit_fixture(None);
        runtime
    }

    #[cfg(test)]
    fn test_input_enabled() -> Self {
        let mut runtime = Self::test_presented();
        runtime.input_fence.enabled_after = Some(0);
        runtime
    }

    fn can_reconcile(&self) -> bool {
        !matches!(
            self.body,
            BodyAvailability::AwaitingMap
                | BodyAvailability::Unavailable
                | BodyAvailability::Destroyed
        ) && self.correction.is_none()
    }
    fn placement(
        &mut self,
        conn: &impl Connection,
        root: u32,
        window: &mut ManagedProbeWindow,
        bounds: &crate::geometry::ValidOriginBounds,
    ) -> Result<(), HostError> {
        if !self.can_reconcile() {
            return Ok(());
        }
        let actual = self.look_at_window(window, conn, root)?;
        self.placement_snapshot(conn, window, actual, bounds)
    }
    fn placement_snapshot(
        &mut self,
        conn: &impl Connection,
        window: &mut ManagedProbeWindow,
        actual: crate::geometry::Rect,
        bounds: &crate::geometry::ValidOriginBounds,
    ) -> Result<(), HostError> {
        if actual.size() != self.committed_size()? {
            self.invalidate_frame_and_fence(conn, window);
            return Err(format!(
                "Unsupported body dimensions on placement verification: {}",
                actual.size()
            )
            .into());
        }
        if !bounds.contains(actual.origin()) && !self.input_fence.blocked {
            self.fence_visibility_input(conn, window)?;
            self.body = BodyAvailability::Validating;
        }
        self.placement_with(window, actual, bounds, |window, target| {
            window.configure_position(conn, target)
        })
    }
    fn placement_with(
        &mut self,
        window: &mut ManagedProbeWindow,
        actual: crate::geometry::Rect,
        bounds: &crate::geometry::ValidOriginBounds,
        request: impl FnOnce(&mut ManagedProbeWindow, Point) -> Result<(), HostError>,
    ) -> Result<(), HostError> {
        if !self.can_reconcile() {
            return Ok(());
        }
        if actual.size() != self.committed_size()? {
            return Err(format!(
                "Unsupported body dimensions on placement verification: {}",
                actual.size()
            )
            .into());
        }
        window.confirmed_origin = actual.origin();
        self.settle_window(window);
        let here = self.position();
        let target = bounds.clamp(here);
        if target == here {
            self.body = BodyAvailability::Ready;
        } else {
            self.body = BodyAvailability::Validating;
            if self.input_fence.blocked && self.input_fence.automatic_correction_blocked {
                return Ok(());
            }
            self.move_window(window, target, request)?;
            self.correction = Some((target, Instant::now() + CONFIRMATION_TIMEOUT));
            loud!(Out, "[PLACEMENT] Changed bounds require one corrective placement to {target}; awaiting verification");
        }
        Ok(())
    }
    fn check_correction(
        &mut self,
        now: Instant,
        actual: Point,
        bounds: &crate::geometry::ValidOriginBounds,
    ) -> Result<bool, HostError> {
        let Some((target, deadline)) = self.correction else {
            return Ok(false);
        };
        if now < deadline {
            return Ok(false);
        }
        self.correction = None;
        if actual != target {
            return Err(format!("WM refused necessary bounds correction: requested {target}, confirmed {actual}; will not retry").into());
        }
        self.body = if bounds.clamp(actual) == actual {
            BodyAvailability::Ready
        } else {
            BodyAvailability::Validating
        };
        Ok(true)
    }
}

#[cfg(test)]
#[path = "probe_tests/map_input_tests.rs"]
mod map_input_tests;

#[cfg(test)]
#[path = "probe_tests/visibility_fence_tests.rs"]
mod visibility_fence_tests;

/// Internal service evidence, not a remote OperationResult or a WM acknowledgement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LayerOutcome {
    AlreadyMatches,
    Waiting,
    Confirmed,
    Unsupported,
    Unverifiable,
    TimedOut(layer::Phase),
    Interrupted(layer::Phase),
    Busy,
}

fn layer_read_outcome(
    layers: &mut LayerController,
    issue: RemoteLayerIssue,
    outer_deadline: Option<Instant>,
    now: Instant,
) -> LayerOutcome {
    if issue == RemoteLayerIssue::Waiting {
        if layers
            .deadline()
            .or(outer_deadline)
            .is_some_and(|dl| now >= dl)
        {
            let phase = layers.abort().map_or(layer::Phase::AwaitFinal, |p| p.phase);
            LayerOutcome::TimedOut(phase)
        } else {
            LayerOutcome::Waiting
        }
    } else if issue == RemoteLayerIssue::Unsupported {
        LayerOutcome::Unsupported
    } else {
        LayerOutcome::Unverifiable
    }
}

fn abort_layer(layers: &mut LayerController, reason: &str) -> Option<LayerOutcome> {
    let pending = layers.abort();
    if pending.is_some() {
        same!(
            Err,
            "[LAYER] Operation ended: {reason}; target={:?}, last readable={:?}, phase={:?}",
            layers.desired,
            layers.observed,
            pending.map(|p| p.phase)
        );
    }
    pending.map(|p| LayerOutcome::Interrupted(p.phase))
}

fn read_layer_with(
    layers: &mut LayerController,
    read: &mut impl FnMut() -> Result<Result<ObservedLayer, RemoteLayerIssue>, HostError>,
) -> Result<Result<ObservedLayer, RemoteLayerIssue>, HostError> {
    match read()? {
        Ok(observed) => Ok(Ok(observed)),
        Err(RemoteLayerIssue::Waiting) => Ok(Err(RemoteLayerIssue::Waiting)),
        Err(reason) => {
            same!(
                Err,
                "[LAYER] Unverifiable state: {reason:?}; last readable={:?}",
                layers.observed
            );
            abort_layer(layers, "layer qualification failed");
            Ok(Err(reason))
        }
    }
}

fn validate_layer_support(
    layers: &mut LayerController,
    advertised: PropertyResult<LayerSupport>,
) -> Option<LayerOutcome> {
    let pending = layers.pending()?;
    match advertised {
        Ok(support) if support.allows(pending.required) => None,
        support => {
            same!(
                Err,
                "[LAYER] Required advertised support {:?} unavailable: {support:?}",
                pending.required
            );
            abort_layer(layers, "unsupported or malformed _NET_SUPPORTED");
            Some(if support.is_ok() {
                LayerOutcome::Unsupported
            } else {
                LayerOutcome::Unverifiable
            })
        }
    }
}

/// Bounded orchestration shared by real requests and deterministic host fakes.
/// Reads return protocol errors separately from recoverable property problems.
fn service_layer_with(
    layers: &mut LayerController,
    request: Option<Layer>,
    read: impl FnMut() -> Result<PropertyResult<ObservedLayer>, HostError>,
    support: impl FnMut() -> Result<PropertyResult<LayerSupport>, HostError>,
    send: impl FnMut(Mutation) -> Result<(), HostError>,
    now: impl FnMut() -> Instant,
) -> Result<LayerOutcome, HostError> {
    service_layer_bounded_with(layers, request, None, read, support, send, now)
}

fn service_layer_bounded_with(
    layers: &mut LayerController,
    request: Option<Layer>,
    outer_deadline: Option<Instant>,
    mut read: impl FnMut() -> Result<PropertyResult<ObservedLayer>, HostError>,
    support: impl FnMut() -> Result<PropertyResult<LayerSupport>, HostError>,
    mut send: impl FnMut(Mutation) -> Result<(), HostError>,
    now: impl FnMut() -> Instant,
) -> Result<LayerOutcome, HostError> {
    service_qualified_layer_with(
        layers,
        request,
        outer_deadline,
        false,
        || {
            read().map(|r| {
                r.map_err(|reason| {
                    same!(Err, "[LAYER] Property observation failed: {reason}");
                    RemoteLayerIssue::Unverifiable
                })
            })
        },
        support,
        |mutation| send(mutation).map(|()| true),
        now,
    )
}

/// Same G1 bounded adapter, with a narrow transient remote-read result. Local
/// property errors still terminate as Unverifiable through the wrapper above.
#[allow(clippy::too_many_arguments)]
fn service_qualified_layer_with(
    layers: &mut LayerController,
    request: Option<Layer>,
    outer_deadline: Option<Instant>,
    remote: bool,
    mut read: impl FnMut() -> Result<Result<ObservedLayer, RemoteLayerIssue>, HostError>,
    mut support: impl FnMut() -> Result<PropertyResult<LayerSupport>, HostError>,
    mut send: impl FnMut(Mutation) -> Result<bool, HostError>,
    mut now: impl FnMut() -> Instant,
) -> Result<LayerOutcome, HostError> {
    if let Some(target) = request {
        if layers.pending().is_some() {
            same!(
                Out,
                "[LAYER] Request {target:?} rejected: busy with {:?}",
                layers.desired
            );
            return Ok(LayerOutcome::Busy);
        }
        same!(Out, "[LAYER] Requested {target:?}");
    }
    let accepted = now();
    let result = (|| {
        let observed = match read_layer_with(layers, &mut read)? {
            Ok(observed) => observed,
            Err(issue) => return Ok(layer_read_outcome(layers, issue, outer_deadline, now())),
        };
        let previous = layers.observed;
        if remote && remote_layer_interrupted(layers, observed) {
            return Ok(abort_layer(layers, "incompatible remote layer change").unwrap());
        }
        let mut step = match request {
            Some(target) => match outer_deadline {
                Some(deadline) => layers.begin_bounded(target, observed, accepted, deadline),
                None => layers.begin(target, observed, accepted),
            },
            None => layers.observe(observed, now()),
        };
        if previous != Some(observed) {
            same!(Out, "[LAYER] Fresh observed state: {observed:?}");
        }
        loop {
            match step {
                Step::Send(mutation) => {
                    // The entire planned transition is preflighted before its
                    // first mutation and rechecked before a possible addition.
                    // If time expires during a read/check, only a final read is allowed.
                    if !layers.deadline().is_some_and(|deadline| now() >= deadline) {
                        let advertised = support()?;
                        if !layers.deadline().is_some_and(|deadline| now() >= deadline) {
                            if let Some(outcome) = validate_layer_support(layers, advertised) {
                                return Ok(outcome);
                            }
                        }
                    }
                    if layers.deadline().is_some_and(|deadline| now() >= deadline) {
                        let observed = match read_layer_with(layers, &mut read)? {
                            Ok(observed) => observed,
                            Err(issue) => {
                                return Ok(layer_read_outcome(layers, issue, outer_deadline, now()))
                            }
                        };
                        if remote && remote_layer_interrupted(layers, observed) {
                            return Ok(
                                abort_layer(layers, "incompatible remote layer change").unwrap()
                            );
                        }
                        step = layers.observe(observed, now());
                        continue;
                    }
                    if !send(mutation)? {
                        layers.abort();
                        return Ok(LayerOutcome::Unverifiable);
                    }
                    same!(
                        Out,
                        "[LAYER] X11 checked {mutation:?}; awaiting fresh WM state"
                    );
                    let observed = match read_layer_with(layers, &mut read)? {
                        Ok(observed) => observed,
                        Err(issue) => {
                            return Ok(layer_read_outcome(layers, issue, outer_deadline, now()))
                        }
                    };
                    same!(Out, "[LAYER] Fresh observed state: {observed:?}");
                    if remote && remote_layer_interrupted(layers, observed) {
                        return Ok(abort_layer(layers, "incompatible remote layer change").unwrap());
                    }
                    step = layers.observe(observed, now());
                }
                Step::AlreadyMatches => {
                    same!(
                        Out,
                        "[LAYER] Already matches {:?}; no mutation or support proof",
                        layers.desired
                    );
                    return Ok(LayerOutcome::AlreadyMatches);
                }
                Step::Confirmed => {
                    same!(Out, "[LAYER] Confirmed property state {:?}; visual stacking requires owner observation", layers.observed);
                    return Ok(LayerOutcome::Confirmed);
                }
                Step::TimedOut(phase) => {
                    same!(Err, "[LAYER] Timeout: target={:?}, last readable={:?}, phase={phase:?}; no retry", layers.desired, layers.observed);
                    return Ok(LayerOutcome::TimedOut(phase));
                }
                Step::Busy => return Ok(LayerOutcome::Busy),
                Step::Waiting => return Ok(LayerOutcome::Waiting),
            }
        }
    })();
    if result.is_err() {
        abort_layer(layers, "fatal X11 layer operation failure");
    }
    result
}

fn remote_layer_interrupted(layers: &LayerController, observed: ObservedLayer) -> bool {
    layers
        .pending()
        .is_some_and(|p| p.phase == layer::Phase::AwaitFinal)
        && layers.desired == Some(Layer::Above)
        && observed == ObservedLayer::Below
}

fn service_layer(
    conn: &impl Connection,
    atoms: &LayerAtoms,
    root: u32,
    body: u32,
    layers: &mut LayerController,
    request: Option<Layer>,
) -> Result<(), HostError> {
    service_layer_with(
        layers,
        request,
        || atoms.read_body(conn, body),
        || atoms.read_support(conn, root),
        |mutation| atoms.send(conn, root, body, mutation),
        Instant::now,
    )
    .map(|_| ())
}

fn layer_property_event(event: &Event, body: u32, atoms: &LayerAtoms) -> bool {
    matches!(event, Event::PropertyNotify(ev) if ev.window == body && ev.atom == atoms.state)
}

fn service_layer_support_event_with(
    layers: &mut LayerController,
    read_support: impl FnOnce() -> Result<PropertyResult<LayerSupport>, HostError>,
    final_observation: impl FnOnce(&mut LayerController) -> Result<(), HostError>,
    mut now: impl FnMut() -> Instant,
) -> Result<(), HostError> {
    let Some(deadline) = layers.deadline() else {
        return Ok(());
    };
    // An expired operation needs only its final body observation, not capabilities.
    if now() >= deadline {
        return final_observation(layers);
    }
    let advertised = read_support()?;
    if now() >= deadline {
        final_observation(layers)
    } else {
        validate_layer_support(layers, advertised);
        Ok(())
    }
}

fn interrupts_layer(
    event: &Event,
    root: u32,
    body: u32,
    atoms: &x11::monitors::LayoutAtoms,
) -> bool {
    relevant_layout_event(event, root, body, atoms)
        || matches!(event, Event::MapNotify(ev) if ev.window == body)
        || matches!(event, Event::UnmapNotify(ev) if ev.window == body)
        || matches!(event, Event::DestroyNotify(ev) if ev.window == body)
}

fn relevant_layout_event(
    event: &Event,
    root: u32,
    window: u32,
    atoms: &x11::monitors::LayoutAtoms,
) -> bool {
    match event {
        Event::RandrScreenChangeNotify(_) | Event::RandrNotify(_) => true,
        Event::ConfigureNotify(ev) => ev.window == root,
        Event::PropertyNotify(ev) => {
            (ev.window == root && (ev.atom == atoms.workarea || ev.atom == atoms.current_desktop))
                || (ev.window == window && ev.atom == atoms.wm_desktop)
        }
        _ => false,
    }
}

fn held_buttons(state: x11rb::protocol::xproto::KeyButMask) -> u16 {
    (u16::from(state) >> 8) & 31
}
fn buttons_after_release(state: x11rb::protocol::xproto::KeyButMask, button: u8) -> u16 {
    let buttons = held_buttons(state);
    if (1..=5).contains(&button) {
        buttons & !(1 << (button - 1))
    } else {
        buttons
    }
}
fn pointer_event(event: &Event) -> Option<(u32, u32, Point, bool, bool)> {
    match event {
        Event::ButtonPress(ev) | Event::ButtonRelease(ev) => Some((
            ev.event,
            ev.time,
            Point::new(ev.root_x.into(), ev.root_y.into()),
            ev.same_screen,
            ev.response_type & 0x80 != 0,
        )),
        Event::MotionNotify(ev) => Some((
            ev.event,
            ev.time,
            Point::new(ev.root_x.into(), ev.root_y.into()),
            ev.same_screen,
            ev.response_type & 0x80 != 0,
        )),
        _ => None,
    }
}
fn popup_lifecycle(event: &Event, popup: Option<PopupInputGate>, sequence: u64) -> bool {
    let Some(popup) = popup else {
        return false;
    };
    if sequence < popup.creation_sequence {
        return false;
    }
    match event {
        Event::UnmapNotify(ev) => popup.window == ev.window && ev.response_type & 0x80 == 0,
        Event::DestroyNotify(ev) => popup.window == ev.window && ev.response_type & 0x80 == 0,
        _ => false,
    }
}
/// Release has already been attempted; destruction must still run on failure.
fn cleanup_menu_with<T>(
    popup: &mut Option<T>,
    release: Result<(), HostError>,
    destroy: impl FnOnce(&T) -> Result<(), HostError>,
) -> Result<(), HostError> {
    let cleanup = popup.as_ref().map_or(Ok(()), destroy);
    let result = release.and(cleanup);
    if result.is_ok() {
        *popup = None;
    }
    result
}
fn interrupts_pending_movement(
    event: &Event,
    root: u32,
    window: u32,
    atoms: &x11::monitors::LayoutAtoms,
) -> bool {
    relevant_layout_event(event, root, window, atoms)
        || match event {
            Event::ButtonPress(ev) => ev.event == window && ev.detail == 3,
            Event::UnmapNotify(ev) => ev.window == window,
            Event::DestroyNotify(ev) => ev.window == window,
            Event::ClientMessage(ev) => ev.window == window,
            Event::Error(_) => true,
            _ => false,
        }
}

/// Small injected seam for owner progression. The active request, deadline and
/// progress stay in ControlWindow; the native adapter owns no request or queue.
trait VisibilityHost {
    fn restoration_allowed(&mut self) -> Result<bool, HostError> {
        Ok(true)
    }
    fn now(&self) -> Instant;
    fn layer_atoms(&self) -> LayerAtoms;
    fn observe(&mut self) -> Result<x11::visibility::VisibilitySnapshot, HostError>;
    fn noop_ready(&self) -> bool;
    fn placement_busy(&self) -> bool;
    fn fenced(&self) -> bool;
    fn fence_settled(&self) -> bool;
    fn deferred_placement(&mut self, placement: &ShowPlacement) -> Result<bool, HostError>;
    fn fence(&mut self) -> Result<(), HostError>;
    /// True only after the single WM_CHANGE_STATE dispatch and successful check.
    fn iconify(&mut self, deadline: Instant, dispatched: &mut bool) -> Result<bool, HostError>;
    /// True only after MapWindow dispatch/check; `dispatched` also retains any
    /// earlier user-time mutation, including on expiry or a native error.
    fn restore(&mut self, deadline: Instant, dispatched: &mut bool) -> Result<bool, HostError>;
    /// One checked WM-directed HIDDEN request for Openbox off-workspace state.
    /// True only after dispatch/check; neither ADD nor REMOVE implies success.
    fn hidden(
        &mut self,
        hidden: bool,
        deadline: Instant,
        dispatched: &mut bool,
    ) -> Result<bool, HostError>;
    fn placement(&mut self) -> Result<ShowPlacement, HostError>;
    fn correct(
        &mut self,
        target: Point,
        deadline: Instant,
        dispatched: &mut bool,
    ) -> Result<Option<Instant>, HostError>;
    fn enable(
        &mut self,
        snapshot: &x11::visibility::VisibilitySnapshot,
        placement: &InputPlacement,
        deadline: Option<Instant>,
    ) -> Result<bool, HostError>;
    /// Only the internal Recover composition uses strict Stage-B evidence.
    fn recover_evidence(&mut self, _destination: u32) -> Result<HereEvidence, HostError> {
        Err("Recover requires the strict destination adapter".into())
    }
    fn recover_owned(&mut self) -> Result<bool, HostError> {
        Err("Recover requires fresh selection ownership".into())
    }
    fn recover_geometry(
        &mut self,
        _layout: control::DestinationIdentity,
    ) -> Result<geometry::Rect, HostError> {
        Err("Recover requires actual root geometry".into())
    }
    fn restrict_recover_correction(&mut self) {}
    fn recover_input_ready(&self) -> bool {
        self.noop_ready()
    }
    fn restore_recover(
        &mut self,
        _operation: &mut control::ActiveOperation,
        _deadline: Instant,
        _dispatched: &mut bool,
    ) -> Result<bool, HostError> {
        Err("Recover requires guarded native restoration".into())
    }
}

struct ShowPlacement {
    body_size: Size,
    input: InputPlacement,
    area: crate::geometry::Rect,
    current_desktop: u32,
}

fn show_result(
    operation: &mut control::ActiveOperation,
    status: control::Status,
    reason: control::Reason,
    confirmed: Option<control::ConfirmedVisibility>,
) -> control::OperationResult {
    operation.detail.reason = reason;
    operation.detail.progress.not_minimized_confirmed = confirmed.is_some();
    operation.detail.progress.input_ready =
        confirmed == Some(control::ConfirmedVisibility::NotMinimizedHere);
    operation.detail.progress.placement_deferred =
        confirmed == Some(control::ConfirmedVisibility::NotMinimizedElsewhere);
    control::OperationResult::new(
        control::Command::Show,
        status,
        operation.detail,
        control::Confirmation {
            visibility: confirmed,
            above: false,
        },
    )
    .expect("Show terminal evidence must satisfy the accepted result contract")
}

fn hide_result(
    operation: &mut control::ActiveOperation,
    status: control::Status,
    reason: control::Reason,
) -> control::OperationResult {
    operation.detail.reason = reason;
    control::OperationResult::new(
        control::Command::Hide,
        status,
        operation.detail,
        control::Confirmation {
            visibility: (status == control::Status::Success)
                .then_some(control::ConfirmedVisibility::Minimized),
            above: false,
        },
    )
    .expect("Hide success requires fresh coherent minimization with known workspace")
}

/// Hide always settles input, even for an already minimized body. There is no
/// placement work here: the existing fence invalidates local corrections too.
fn service_hide_with(
    operation: &mut control::ActiveOperation,
    host: &mut impl VisibilityHost,
) -> Result<Option<control::OperationResult>, HostError> {
    use control::{HidePhase, Reason, Status, Visibility};
    operation.hide.observe = false;
    if operation.hide.phase == HidePhase::Fence && host.now() < operation.deadline {
        operation.detail.reason = Reason::ReleaseFailed;
        host.fence()?;
        operation.hide.phase = HidePhase::Fenced;
    }
    let started_expired = host.now() >= operation.deadline;
    let (snapshot, reason) = observe_visibility(operation, host)?;
    if let Some(reason) = reason {
        return Ok(Some(hide_result(operation, Status::Failed, reason)));
    }
    if !started_expired && host.now() >= operation.deadline {
        return service_hide_final(operation, host);
    }
    if visibility_observation_eligible(operation, &snapshot) {
        if operation.hide.phase != HidePhase::Fence && !host.fence_settled() {
            operation.detail.reason = Reason::ReleaseFailed;
            return Err("Hide input fence has unsettled obligations".into());
        }
        if snapshot.candidate.visibility == Visibility::Minimized {
            return service_hide_final(operation, host);
        }
        if operation.hide.phase == HidePhase::Fenced && host.now() < operation.deadline {
            let elsewhere = snapshot.candidate.visibility == Visibility::NotMinimizedElsewhere;
            operation.hide.phase = if elsewhere {
                HidePhase::HiddenAddAttempted
            } else {
                HidePhase::IconifyAttempted
            };
            operation.detail.reason = Reason::X11Failure;
            let requested = if elsewhere {
                host.hidden(
                    true,
                    operation.deadline,
                    &mut operation.detail.progress.host_mutation_dispatched,
                )?
            } else {
                host.iconify(
                    operation.deadline,
                    &mut operation.detail.progress.host_mutation_dispatched,
                )?
            };
            if requested {
                operation.hide.phase = if elsewhere {
                    HidePhase::HiddenAddRequested
                } else {
                    HidePhase::IconifyRequested
                };
            }
            if host.now() >= operation.deadline {
                return service_hide_final(operation, host);
            }
            // Drain buffered WM notifications before waiting. No acknowledgement
            // or continued Iconic/no-HIDDEN state can complete this operation.
            return Ok(None);
        }
    }
    if host.now() >= operation.deadline {
        return Ok(Some(hide_result(
            operation,
            Status::Failed,
            Reason::ConfirmationTimeout,
        )));
    }
    Ok(None)
}

fn service_hide_final(
    operation: &mut control::ActiveOperation,
    host: &mut impl VisibilityHost,
) -> Result<Option<control::OperationResult>, HostError> {
    use control::{HidePhase, Reason, Status, Visibility};
    let (fresh, reason) = observe_visibility(operation, host)?;
    if let Some(reason) = reason {
        return Ok(Some(hide_result(operation, Status::Failed, reason)));
    }
    if visibility_observation_eligible(operation, &fresh)
        && fresh.candidate.visibility == Visibility::Minimized
        && operation.hide.phase != HidePhase::Fence
        && host.fence_settled()
    {
        return Ok(Some(hide_result(operation, Status::Success, Reason::None)));
    }
    // A contradictory final candidate may still settle before the fixed deadline.
    Ok((host.now() >= operation.deadline)
        .then(|| hide_result(operation, Status::Failed, Reason::ConfirmationTimeout)))
}

fn service_visibility_with(
    operation: &mut control::ActiveOperation,
    host: &mut impl VisibilityHost,
) -> Result<Option<control::OperationResult>, HostError> {
    match operation.command {
        control::Command::Show => service_show_safely_with(operation, host),
        control::Command::Hide => {
            let outcome = service_hide_with(operation, host)?;
            if outcome
                .as_ref()
                .is_some_and(|r| r.status() == control::Status::Failed)
            {
                // Recovery is independent of the terminal outcome and never retries
                // iconification. Unverifiable/elsewhere bodies retain the fence for
                // later lifecycle evidence, even when no further command arrives.
                if let Err(error) = restore_deferred_input(host) {
                    operation.detail.reason = control::Reason::X11Failure;
                    return Err(error);
                }
            }
            Ok(outcome)
        }
        control::Command::BringTop => unreachable!("Bring Top uses the remote composition service"),
        control::Command::LayerAbove
        | control::Command::LayerNormal
        | control::Command::LayerBelow
        | control::Command::Send
        | control::Command::BringHere => {
            Err("Bring Here requires the dedicated Here owner service".into())
        }
        control::Command::Recover => {
            Err("Recover requires the dedicated placement owner service".into())
        }
    }
}

fn recover_top(operation: &control::ActiveOperation) -> bool {
    operation.command == control::Command::Recover
        && operation.recover_phase == control::RecoverPhase::Top
}

fn destination_evidence(
    evidence: &HereEvidence,
) -> Result<control::DestinationIdentity, control::Reason> {
    let layout = evidence.layout.as_ref().copied().map_err(|error| {
        failed!(Err, "[HERE] Destination evidence", error, Fault::Other);
        here_destination_reason(error)
    });
    let sticky = evidence
        .snapshot
        .observation
        .as_ref()
        .is_some_and(|o| o.desktop == control::Evidence::Readable(u32::MAX));
    if sticky || evidence.snapshot.candidate.reason == control::Reason::Unsupported {
        layout.and(Err(control::Reason::Unsupported))
    } else {
        layout
    }
}

fn read_recover_top(
    operation: &mut control::ActiveOperation,
    host: &mut impl VisibilityHost,
) -> Result<(HereEvidence, control::HereDecision), HostError> {
    if operation.placement.invalidation_reason() == Some(control::Reason::OwnershipLost)
        || !host.recover_owned()?
    {
        reject_recover(operation, control::Reason::OwnershipLost);
        return Ok((
            unavailable_recover_evidence(),
            control::HereDecision::Invalid(control::Reason::OwnershipLost),
        ));
    }
    let evidence = host.recover_evidence(operation.placement.destination_desktop)?;
    if !host.recover_owned()? {
        reject_recover(operation, control::Reason::OwnershipLost);
    }
    let decision =
        operation.observe_recover_top(destination_evidence(&evidence), evidence.observation);
    if decision == control::HereDecision::Destination && operation.show.baseline.is_none() {
        operation.show.baseline = Some(control::VisibilityBaseline {
            desktop: operation.placement.destination_desktop,
            current_desktop: operation.placement.destination_desktop,
            layer: evidence.observation.layer,
        });
    }
    Ok((evidence, decision))
}

/// No native evidence is acquired after proven owner loss. This unavailable
/// snapshot only carries the already-latched lifecycle outcome to the borrower.
fn unavailable_recover_evidence() -> HereEvidence {
    let evidence = control::VisibilityEvidence {
        destroyed: false,
        wm_state: control::WmState::Malformed,
        map_state: control::Evidence::Malformed,
        hidden: control::Evidence::Malformed,
        workspace: control::Workspace::Unknown,
        capability: control::Capability::Unverifiable,
        coherent: false,
    };
    HereEvidence {
        layout: Err(x11::monitors::destination::DestinationError::Changed),
        observation: control::HereObservation {
            membership: None,
            visibility: control::Visibility::Unknown,
            layer: control::LayerObservation::Unknown,
        },
        snapshot: x11::visibility::VisibilitySnapshot {
            observation: None,
            evidence,
            candidate: control::classify(evidence),
            layer: control::LayerObservation::Unknown,
        },
    }
}

fn reject_recover(operation: &mut control::ActiveOperation, reason: control::Reason) {
    operation.placement.invalidate_here(reason);
    operation.detail.reason = reason;
    operation.detail.progress.input_ready = false;
}

/// A guard veto is ordinary evidence failure, never a fabricated HostError.
fn recover_visibility_guard(
    operation: &mut control::ActiveOperation,
    host: &mut impl VisibilityHost,
) -> Result<bool, HostError> {
    let (_, decision) = read_recover_top(operation, host)?;
    if decision != control::HereDecision::Destination {
        let reason = match decision {
            control::HereDecision::Invalid(reason) => reason,
            _ => control::Reason::Unverifiable,
        };
        reject_recover(operation, reason);
        return Ok(false);
    }
    // A minimized origin remains deferred, but restoration must not be used to
    // learn whether an externally resized body still has the fixed canvas.
    let layout = operation
        .placement
        .layout()
        .ok_or("Recover has no admitted destination")?;
    let geometry = host.recover_geometry(layout)?;
    let (_, after) = read_recover_top(operation, host)?;
    if after != control::HereDecision::Destination
        || !operation
            .placement
            .layout()
            .is_some_and(|layout| layout.body_size == geometry.size())
    {
        let reason = operation
            .placement
            .invalidation_reason()
            .unwrap_or(control::Reason::Unverifiable);
        reject_recover(operation, reason);
        return Ok(false);
    }
    if !operation.recover_visibility_mutation_eligible(host.now()) {
        operation.detail.reason = control::Reason::ConfirmationTimeout;
        return Ok(false);
    }
    Ok(true)
}

fn visibility_placement(
    operation: &control::ActiveOperation,
    host: &mut impl VisibilityHost,
) -> Result<ShowPlacement, HostError> {
    if !recover_top(operation) {
        return host.placement();
    }
    let layout = operation
        .placement
        .layout()
        .ok_or("Recover has no admitted destination")?;
    Ok(ShowPlacement {
        body_size: layout.body_size,
        area: layout.usable_area,
        current_desktop: layout.current_desktop,
        input: InputPlacement {
            selected_monitor: layout.monitor_name,
            observed_monitor: layout.monitor_name,
            geometry: host.recover_geometry(layout)?,
            bounds: layout.valid_origins,
        },
    })
}

/// Read-only geometry bracket shared by input enable, each layer dispatch and
/// final proof. Calling it at expiry cannot grant mutation authority.
fn recover_readiness(
    operation: &mut control::ActiveOperation,
    host: &mut impl VisibilityHost,
    input_ready: bool,
) -> Result<Option<(x11::visibility::VisibilitySnapshot, InputPlacement)>, HostError> {
    let (_, before) = read_recover_top(operation, host)?;
    if before != control::HereDecision::Destination {
        return Ok(None);
    }
    let placement = visibility_placement(operation, host)?;
    let (fresh, after) = read_recover_top(operation, host)?;
    if after != control::HereDecision::Destination
        || fresh.observation.visibility != control::Visibility::NotMinimizedHere
        || !operation.confirm_recover_top_readiness(
            placement.input.geometry.origin(),
            placement.input.geometry.size(),
            input_ready && host.recover_input_ready(),
        )
    {
        return Ok(None);
    }
    Ok(Some((fresh.snapshot, placement.input)))
}

fn observe_visibility(
    operation: &mut control::ActiveOperation,
    host: &mut impl VisibilityHost,
) -> Result<(x11::visibility::VisibilitySnapshot, Option<control::Reason>), HostError> {
    use control::{Evidence, LayerObservation, Reason, Visibility, VisibilityBaseline};
    if recover_top(operation) {
        let (evidence, decision) = read_recover_top(operation, host)?;
        let reason = match decision {
            control::HereDecision::Invalid(reason) => Some(reason),
            _ => visibility_layer_issue(host, &evidence.snapshot),
        };
        return Ok((evidence.snapshot, reason));
    }
    operation.detail.reason = Reason::X11Failure;
    let snapshot = host.observe()?;
    operation.detail.visibility = snapshot.candidate.visibility;
    operation.detail.workspace = snapshot.evidence.workspace;
    operation.detail.layer = snapshot.layer;
    operation.detail.reason = snapshot.candidate.reason;
    let terminal = match snapshot.candidate.visibility {
        Visibility::Destroyed => Some(Reason::BodyDestroyed),
        Visibility::Withdrawn => Some(Reason::Withdrawn),
        _ if snapshot.candidate.reason == Reason::Unsupported => Some(Reason::Unsupported),
        _ => None,
    };
    if terminal.is_some() {
        return Ok((snapshot, terminal));
    }
    let (baseline, layout_interrupted) = match operation.command {
        control::Command::Hide => (
            &mut operation.hide.baseline,
            operation.hide.layout_interrupted,
        ),
        control::Command::Show | control::Command::BringTop => (
            &mut operation.show.baseline,
            operation.show.layout_interrupted,
        ),
        control::Command::LayerAbove
        | control::Command::LayerNormal
        | control::Command::LayerBelow
        | control::Command::BringHere
        | control::Command::Recover
        | control::Command::Send => {
            unreachable!("Placement uses its dedicated owner service")
        }
    };
    if layout_interrupted {
        return Ok((snapshot, Some(Reason::LayoutChanged)));
    }
    if snapshot.evidence.coherent {
        if let Some(observed) = &snapshot.observation {
            if let (Evidence::Readable(desktop), Evidence::Readable(current_desktop)) =
                (observed.desktop, observed.current_desktop)
            {
                if let Some(baseline) = *baseline {
                    if desktop != baseline.desktop || current_desktop != baseline.current_desktop {
                        return Ok((snapshot, Some(Reason::LayoutChanged)));
                    }
                    if operation.command != control::Command::BringTop
                        && snapshot.layer != LayerObservation::Unknown
                        && snapshot.layer != baseline.layer
                    {
                        return Ok((snapshot, Some(Reason::LayerChanged)));
                    }
                } else if matches!(
                    snapshot.candidate.visibility,
                    Visibility::Minimized
                        | Visibility::NotMinimizedHere
                        | Visibility::NotMinimizedElsewhere
                ) {
                    if !matches!(
                        snapshot.layer,
                        LayerObservation::Normal
                            | LayerObservation::Above
                            | LayerObservation::Below
                    ) {
                        let reason = if operation.command == control::Command::BringTop {
                            visibility_layer_issue(host, &snapshot).unwrap_or(Reason::Unverifiable)
                        } else {
                            Reason::Unverifiable
                        };
                        return Ok((snapshot, Some(reason)));
                    }
                    if operation.command == control::Command::BringTop {
                        operation.bring_top.minimized_at_start =
                            snapshot.candidate.visibility == Visibility::Minimized;
                    }
                    *baseline = Some(VisibilityBaseline {
                        desktop,
                        current_desktop,
                        layer: snapshot.layer,
                    });
                }
            }
        }
    }
    if operation.command == control::Command::BringTop
        && snapshot.evidence.coherent
        && baseline.is_some()
    {
        if operation.bring_top.minimized_at_start
            && matches!(
                snapshot.candidate.visibility,
                Visibility::NotMinimizedHere | Visibility::NotMinimizedElsewhere
            )
        {
            operation.bring_top.restoration_confirmed = true;
        }
        if let Some(reason) = visibility_layer_issue(host, &snapshot) {
            return Ok((snapshot, Some(reason)));
        }
    }
    Ok((snapshot, None))
}

fn visibility_layer_issue(
    host: &impl VisibilityHost,
    snapshot: &x11::visibility::VisibilitySnapshot,
) -> Option<control::Reason> {
    use control::{Evidence, LayerObservation, Reason};
    let atoms = host.layer_atoms();
    let Some(observation) = snapshot.observation.as_ref() else {
        return Some(Reason::Unverifiable);
    };
    let Evidence::Readable(support) = &observation.supported else {
        return Some(Reason::Unverifiable);
    };
    if ![atoms.state, atoms.above, atoms.below]
        .iter()
        .all(|a| support.contains(a))
    {
        return Some(Reason::Unsupported);
    }
    matches!(
        snapshot.layer,
        LayerObservation::Unknown | LayerObservation::Conflict
    )
    .then_some(Reason::Unverifiable)
}

fn visibility_observation_eligible(
    operation: &control::ActiveOperation,
    snapshot: &x11::visibility::VisibilitySnapshot,
) -> bool {
    if recover_top(operation) {
        return operation.placement.invalidation_reason().is_none()
            && operation.placement.proof.current.destination
            && matches!(
                snapshot.candidate.visibility,
                control::Visibility::Minimized | control::Visibility::NotMinimizedHere
            );
    }
    let baseline = match operation.command {
        control::Command::Hide => operation.hide.baseline,
        control::Command::Show | control::Command::BringTop => operation.show.baseline,
        control::Command::LayerAbove
        | control::Command::LayerNormal
        | control::Command::LayerBelow
        | control::Command::BringHere
        | control::Command::Recover
        | control::Command::Send => return false,
    };
    baseline.is_some_and(|b| {
        if operation.command == control::Command::BringTop {
            matches!(
                snapshot.layer,
                control::LayerObservation::Normal
                    | control::LayerObservation::Above
                    | control::LayerObservation::Below
            )
        } else {
            snapshot.layer == b.layer
        }
    }) && matches!(
        snapshot.candidate.visibility,
        control::Visibility::Minimized
            | control::Visibility::NotMinimizedHere
            | control::Visibility::NotMinimizedElsewhere
    )
}

fn validate_show_placement(
    operation: &mut control::ActiveOperation,
    placement: &ShowPlacement,
) -> Result<Option<control::Reason>, HostError> {
    let input = &placement.input;
    if recover_top(operation) {
        let valid = operation.placement.layout().is_some_and(|layout| {
            input.selected_monitor == layout.monitor_name
                && input.observed_monitor == layout.monitor_name
                && input.geometry.size() == layout.body_size
                && input.bounds == layout.valid_origins
                && placement.area == layout.usable_area
                && placement.current_desktop == layout.destination_desktop
        });
        return Ok((!valid).then_some(control::Reason::Unverifiable));
    }
    if input.selected_monitor == 0 || input.selected_monitor != input.observed_monitor {
        return Err(
            "Retained monitor disappeared during Show; automatic migration is unsupported".into(),
        );
    }
    if input.geometry.size() != placement.body_size {
        return Err(Fault::BodyResized.attach("Body resized during Show placement verification"));
    }
    if operation
        .show
        .baseline
        .is_none_or(|b| b.current_desktop != placement.current_desktop)
        || operation
            .show
            .area
            .is_some_and(|area| area != placement.area)
    {
        return Ok(Some(control::Reason::LayoutChanged));
    }
    operation.show.area = Some(placement.area);
    Ok(None)
}

/// Each invocation is bounded and returns to the existing event loop. Relevant
/// events only request re-observation; they never confirm a phase or extend time.
#[derive(Debug, Clone, Copy)]
enum VisibilityCompletion {
    Ready(control::ConfirmedVisibility),
    Failed(control::Status, control::Reason),
}

fn visibility_completion(
    operation: &mut control::ActiveOperation,
    status: control::Status,
    reason: control::Reason,
    confirmed: Option<control::ConfirmedVisibility>,
) -> VisibilityCompletion {
    operation.detail.reason = reason;
    match confirmed {
        Some(visibility) if status == control::Status::Success => {
            VisibilityCompletion::Ready(visibility)
        }
        _ => VisibilityCompletion::Failed(status, reason),
    }
}

fn visibility_cutoff(operation: &control::ActiveOperation) -> Instant {
    if operation.command == control::Command::BringTop || recover_top(operation) {
        operation
            .bring_top
            .visibility_cutoff
            .min(operation.deadline)
    } else {
        operation.deadline
    }
}

fn service_show_with(
    operation: &mut control::ActiveOperation,
    host: &mut impl VisibilityHost,
) -> Result<Option<control::OperationResult>, HostError> {
    service_visibility_stage_with(operation, host).map(|outcome| {
        outcome.map(|completion| match completion {
            VisibilityCompletion::Ready(visibility) => show_result(
                operation,
                control::Status::Success,
                control::Reason::None,
                Some(visibility),
            ),
            VisibilityCompletion::Failed(status, reason) => {
                show_result(operation, status, reason, None)
            }
        })
    })
}

fn service_visibility_stage_with(
    operation: &mut control::ActiveOperation,
    host: &mut impl VisibilityHost,
) -> Result<Option<VisibilityCompletion>, HostError> {
    use control::{ConfirmedVisibility, Reason, ShowPhase, Stage, Status, Visibility};
    operation.show.observe = false;
    if operation.show.phase == ShowPhase::Observe
        && host.placement_busy()
        && host.now() < visibility_cutoff(operation)
    {
        operation.detail.stage = Stage::Preflight;
        return Ok(Some(visibility_completion(
            operation,
            Status::Busy,
            Reason::Busy,
            None,
        )));
    }
    let started_expired = host.now() >= visibility_cutoff(operation);
    let (mut snapshot, reason) = observe_visibility(operation, host)?;
    if let Some(reason) = reason {
        return Ok(Some(visibility_completion(
            operation,
            Status::Failed,
            reason,
            None,
        )));
    }
    // If synchronous observation crossed expiry, this is the single final fresh
    // read. No subsequent visibility, geometry or enabling mutation is permitted.
    let mut expired = host.now() >= visibility_cutoff(operation);
    if expired && !started_expired {
        return service_visibility_stage_final(operation, host);
    }
    if !visibility_observation_eligible(operation, &snapshot) {
        return Ok(expired.then(|| {
            visibility_completion(operation, Status::Failed, Reason::ConfirmationTimeout, None)
        }));
    }
    if operation.show.phase == ShowPhase::Observe {
        let local_noop =
            snapshot.candidate.visibility == Visibility::NotMinimizedHere && host.noop_ready();
        if !local_noop && !host.fenced() {
            if expired {
                return Ok(Some(visibility_completion(
                    operation,
                    Status::Failed,
                    Reason::ConfirmationTimeout,
                    None,
                )));
            }
            operation.detail.reason = Reason::ReleaseFailed;
            host.fence()?;
            operation.show.phase = ShowPhase::Fenced;
            // Fence/cancellation is not permanent permission to map: classify again.
            let (fresh, reason) = observe_visibility(operation, host)?;
            snapshot = fresh;
            if let Some(reason) = reason {
                return Ok(Some(visibility_completion(
                    operation,
                    Status::Failed,
                    reason,
                    None,
                )));
            }
            expired = host.now() >= visibility_cutoff(operation);
            if expired {
                return service_visibility_stage_final(operation, host);
            }
            if !visibility_observation_eligible(operation, &snapshot) {
                return Ok(expired.then(|| {
                    visibility_completion(
                        operation,
                        Status::Failed,
                        Reason::ConfirmationTimeout,
                        None,
                    )
                }));
            }
        } else if host.fenced() {
            if !host.fence_settled() {
                operation.detail.reason = Reason::ReleaseFailed;
                return Err("Existing visibility input fence has unsettled obligations".into());
            }
            operation.show.phase = ShowPhase::Fenced;
        }
    }
    match snapshot.candidate.visibility {
        Visibility::Minimized => {
            if expired {
                return Ok(Some(visibility_completion(
                    operation,
                    Status::Failed,
                    Reason::ConfirmationTimeout,
                    None,
                )));
            }
            if operation.show.phase == ShowPhase::Fenced {
                if recover_top(operation) && !recover_visibility_guard(operation, host)? {
                    return service_visibility_stage_final(operation, host);
                }
                if recover_top(operation) && operation.detail.visibility != Visibility::Minimized {
                    return service_visibility_stage_final(operation, host);
                }
                operation.detail.reason = Reason::X11Failure;
                // Never retry, including on a checked native failure.
                let elsewhere = snapshot.evidence.workspace == control::Workspace::Other;
                operation.show.phase = if elsewhere {
                    ShowPhase::HiddenRemoveAttempted
                } else {
                    ShowPhase::RestoreAttempted
                };
                let requested = if recover_top(operation) {
                    let mut dispatched = false;
                    let result = host.restore_recover(
                        operation,
                        visibility_cutoff(operation),
                        &mut dispatched,
                    );
                    operation.detail.progress.host_mutation_dispatched |= dispatched;
                    result?
                } else if elsewhere {
                    host.hidden(
                        false,
                        visibility_cutoff(operation),
                        &mut operation.detail.progress.host_mutation_dispatched,
                    )?
                } else {
                    host.restore(
                        visibility_cutoff(operation),
                        &mut operation.detail.progress.host_mutation_dispatched,
                    )?
                };
                if requested {
                    operation.show.phase = if elsewhere {
                        ShowPhase::HiddenRemoveRequested
                    } else {
                        ShowPhase::RestoreRequested
                    };
                }
                if !requested || host.now() >= visibility_cutoff(operation) {
                    return service_visibility_stage_final(operation, host);
                }
                // Checked requests may have buffered WM events. Let the loop drain
                // them before another observation or any socket wait.
                return Ok(None);
            }
            Ok(None)
        }
        Visibility::NotMinimizedElsewhere => {
            let (fresh, reason) = observe_visibility(operation, host)?;
            if let Some(reason) = reason {
                return Ok(Some(visibility_completion(
                    operation,
                    Status::Failed,
                    reason,
                    None,
                )));
            }
            if visibility_observation_eligible(operation, &fresh)
                && fresh.candidate.visibility == Visibility::NotMinimizedElsewhere
                && host.fence_settled()
            {
                return Ok(Some(visibility_completion(
                    operation,
                    Status::Success,
                    Reason::None,
                    Some(ConfirmedVisibility::NotMinimizedElsewhere),
                )));
            }
            Ok((host.now() >= visibility_cutoff(operation)).then(|| {
                visibility_completion(operation, Status::Failed, Reason::ConfirmationTimeout, None)
            }))
        }
        Visibility::NotMinimizedHere => {
            operation.stage = Stage::Geometry;
            operation.detail.stage = Stage::Geometry;
            operation.detail.reason = Reason::X11Failure;
            let placement = visibility_placement(operation, host)?;
            if let Some(reason) = validate_show_placement(operation, &placement)? {
                return Ok(Some(visibility_completion(
                    operation,
                    Status::Failed,
                    reason,
                    None,
                )));
            }
            let now = host.now();
            if now >= visibility_cutoff(operation) {
                return service_visibility_stage_final(operation, host);
            }
            if let Some((target, deadline)) = operation.show.correction {
                if now < deadline {
                    return Ok(None);
                }
                if placement.input.geometry.origin() != target {
                    if recover_top(operation) {
                        return Ok(Some(visibility_completion(
                            operation,
                            Status::Failed,
                            Reason::Unverifiable,
                            None,
                        )));
                    }
                    return Err(
                        "WM refused necessary Show bounds correction; will not retry".into(),
                    );
                }
                operation.show.correction = None;
            }
            if !placement
                .input
                .bounds
                .contains(placement.input.geometry.origin())
            {
                if now >= visibility_cutoff(operation)
                    || now + CONFIRMATION_TIMEOUT > visibility_cutoff(operation)
                {
                    return Ok(Some(visibility_completion(
                        operation,
                        Status::Failed,
                        Reason::ConfirmationTimeout,
                        None,
                    )));
                }
                if operation.show.correction_sent {
                    if recover_top(operation) {
                        return Ok(Some(visibility_completion(
                            operation,
                            Status::Failed,
                            Reason::Unverifiable,
                            None,
                        )));
                    }
                    return Err("Show bounds correction no longer valid; will not retry".into());
                }
                // A Ready no-op never cancels or moves an ongoing gesture.
                if !host.fenced() {
                    return Ok(Some(visibility_completion(
                        operation,
                        Status::Busy,
                        Reason::Busy,
                        None,
                    )));
                }
                let target = placement
                    .input
                    .bounds
                    .clamp(placement.input.geometry.origin());
                if recover_top(operation) {
                    if !recover_visibility_guard(operation, host)? {
                        return service_visibility_stage_final(operation, host);
                    }
                    if !operation.consume_recover_top_correction(target, host.now()) {
                        return Ok(Some(visibility_completion(
                            operation,
                            Status::Failed,
                            Reason::ConfirmationTimeout,
                            None,
                        )));
                    }
                    host.restrict_recover_correction();
                }
                if let Some(confirmation) = host.correct(
                    target,
                    visibility_cutoff(operation),
                    &mut operation.detail.progress.host_mutation_dispatched,
                )? {
                    operation.show.correction_sent = true;
                    if !recover_top(operation) {
                        operation.show.correction = Some((target, confirmation));
                    }
                } else {
                    return service_visibility_stage_final(operation, host);
                }
                if host.now() >= visibility_cutoff(operation) {
                    return service_visibility_stage_final(operation, host);
                }
                return Ok(None);
            }
            // Revalidate visibility/preservation after the synchronous geometry reads.
            let (fresh, reason) = observe_visibility(operation, host)?;
            if let Some(reason) = reason {
                return Ok(Some(visibility_completion(
                    operation,
                    Status::Failed,
                    reason,
                    None,
                )));
            }
            if !visibility_observation_eligible(operation, &fresh)
                || fresh.candidate.visibility != Visibility::NotMinimizedHere
            {
                return Ok((host.now() >= visibility_cutoff(operation)).then(|| {
                    visibility_completion(
                        operation,
                        Status::Failed,
                        Reason::ConfirmationTimeout,
                        None,
                    )
                }));
            }
            if host.fenced() {
                if host.now() >= visibility_cutoff(operation) {
                    return service_visibility_stage_final(operation, host);
                }
                operation.detail.reason = Reason::X11Failure;
                let verified = visibility_placement(operation, host)?;
                if let Some(reason) = validate_show_placement(operation, &verified)? {
                    return Ok(Some(visibility_completion(
                        operation,
                        Status::Failed,
                        reason,
                        None,
                    )));
                }
                if verified.input.geometry != placement.input.geometry {
                    return Ok(Some(visibility_completion(
                        operation,
                        Status::Failed,
                        Reason::LayoutChanged,
                        None,
                    )));
                }
                if !host.restoration_allowed()? {
                    return Ok(Some(visibility_completion(
                        operation,
                        Status::Failed,
                        Reason::Unverifiable,
                        None,
                    )));
                }
                operation.show.phase = ShowPhase::EnablingInput;
                let enabled = if recover_top(operation) {
                    let Some((snapshot, input)) = recover_readiness(operation, host, false)? else {
                        reject_recover(operation, Reason::Unverifiable);
                        return service_visibility_stage_final(operation, host);
                    };
                    if input.geometry != verified.input.geometry
                        || !host.fence_settled()
                        || !operation.recover_visibility_mutation_eligible(host.now())
                    {
                        return service_visibility_stage_final(operation, host);
                    }
                    let enabled =
                        host.enable(&snapshot, &input, Some(visibility_cutoff(operation)))?;
                    if operation.placement.correction().is_some() {
                        host.restrict_recover_correction();
                    }
                    enabled
                } else {
                    host.enable(&fresh, &verified.input, Some(visibility_cutoff(operation)))?
                };
                if !enabled {
                    if !host.restoration_allowed()? {
                        return Ok(Some(visibility_completion(
                            operation,
                            Status::Failed,
                            Reason::Unverifiable,
                            None,
                        )));
                    }
                    operation.show.phase = ShowPhase::Fenced;
                    return service_visibility_stage_final(operation, host);
                }
                operation.show.phase = ShowPhase::InputRestored;
            } else if !host.noop_ready() {
                return Ok(Some(visibility_completion(
                    operation,
                    Status::Busy,
                    Reason::Busy,
                    None,
                )));
            }
            service_visibility_stage_final(operation, host)
        }
        _ => unreachable!("eligible classification checked above"),
    }
}

/// Final read-only observation, also used at expiry. Success here requires input
/// that was already safely enabled; expiry never creates new readiness.
fn service_visibility_stage_final(
    operation: &mut control::ActiveOperation,
    host: &mut impl VisibilityHost,
) -> Result<Option<VisibilityCompletion>, HostError> {
    use control::{ConfirmedVisibility, Reason, Status, Visibility};
    if recover_top(operation) {
        let ready = recover_readiness(operation, host, true)?.is_some()
            && host.recover_input_ready()
            && operation.show.correction.is_none();
        return Ok(Some(if ready {
            visibility_completion(
                operation,
                Status::Success,
                Reason::None,
                Some(ConfirmedVisibility::NotMinimizedHere),
            )
        } else {
            let reason = operation.placement.invalidation_reason().unwrap_or(
                if host.now() >= visibility_cutoff(operation) {
                    Reason::ConfirmationTimeout
                } else {
                    Reason::Unverifiable
                },
            );
            visibility_completion(operation, Status::Failed, reason, None)
        }));
    }
    let (snapshot, reason) = observe_visibility(operation, host)?;
    if let Some(reason) = reason {
        return Ok(Some(visibility_completion(
            operation,
            Status::Failed,
            reason,
            None,
        )));
    }
    if visibility_observation_eligible(operation, &snapshot) {
        if snapshot.candidate.visibility == Visibility::NotMinimizedElsewhere
            && host.fence_settled()
        {
            return Ok(Some(visibility_completion(
                operation,
                Status::Success,
                Reason::None,
                Some(ConfirmedVisibility::NotMinimizedElsewhere),
            )));
        }
        if snapshot.candidate.visibility == Visibility::NotMinimizedHere && host.noop_ready() {
            operation.detail.reason = Reason::X11Failure;
            let placement = visibility_placement(operation, host)?;
            if let Some(reason) = validate_show_placement(operation, &placement)? {
                return Ok(Some(visibility_completion(
                    operation,
                    Status::Failed,
                    reason,
                    None,
                )));
            }
            if placement
                .input
                .bounds
                .contains(placement.input.geometry.origin())
                && operation.show.correction.is_none()
            {
                let (fresh, reason) = observe_visibility(operation, host)?;
                if let Some(reason) = reason {
                    return Ok(Some(visibility_completion(
                        operation,
                        Status::Failed,
                        reason,
                        None,
                    )));
                }
                if visibility_observation_eligible(operation, &fresh)
                    && fresh.candidate.visibility == Visibility::NotMinimizedHere
                {
                    return Ok(Some(visibility_completion(
                        operation,
                        Status::Success,
                        Reason::None,
                        Some(ConfirmedVisibility::NotMinimizedHere),
                    )));
                }
            }
        }
    }
    Ok(Some(visibility_completion(
        operation,
        Status::Failed,
        if host.now() >= visibility_cutoff(operation) {
            Reason::ConfirmationTimeout
        } else {
            Reason::Unverifiable
        },
        None,
    )))
}

/// Layer servicing is a host operation; it does not own a second request or
/// controller. Fakes use the same bounded adapter as the native implementation.
trait BringTopHost: VisibilityHost {
    fn qualify_layer(
        &self,
        snapshot: &x11::visibility::VisibilitySnapshot,
        baseline: control::VisibilityBaseline,
    ) -> Result<ObservedLayer, RemoteLayerIssue>;
    fn service_above(
        &mut self,
        operation: &mut control::ActiveOperation,
    ) -> Result<(LayerOutcome, Option<RemoteLayerIssue>), HostError>;
    fn abort_above(&mut self);
    fn layer_deadline(&self) -> Option<Instant>;
}

fn bring_top_failure_status(operation: &control::ActiveOperation) -> control::Status {
    if operation.bring_top.minimized_at_start && operation.bring_top.restoration_confirmed {
        control::Status::Partial
    } else {
        control::Status::Failed
    }
}

/// Current visibility is independent of historical restoration and of input
/// readiness. Even a Partial after destruction must clear current proof bits.
fn bring_top_confirmation(
    snapshot: &x11::visibility::VisibilitySnapshot,
) -> Option<control::ConfirmedVisibility> {
    use control::{ConfirmedVisibility as C, Visibility as V};
    if !snapshot.evidence.coherent {
        return None;
    }
    match snapshot.candidate.visibility {
        V::Minimized => Some(C::Minimized),
        V::NotMinimizedHere => Some(C::NotMinimizedHere),
        V::NotMinimizedElsewhere => Some(C::NotMinimizedElsewhere),
        _ => None,
    }
}

fn bring_top_workspace_preserved(
    operation: &control::ActiveOperation,
    snapshot: &x11::visibility::VisibilitySnapshot,
) -> bool {
    use control::Evidence;
    snapshot.evidence.coherent
        && operation.show.baseline.is_some_and(|baseline| {
            snapshot.observation.as_ref().is_some_and(|observed| {
                observed.desktop == Evidence::Readable(baseline.desktop)
                    && observed.current_desktop == Evidence::Readable(baseline.current_desktop)
            })
        })
}

fn compose_bring_top_result(
    operation: &mut control::ActiveOperation,
    reason: control::Reason,
    confirmed: control::Confirmation,
    ready: bool,
    allow_success: bool,
) -> control::OperationResult {
    use control::{ConfirmedVisibility as C, Reason, Status};
    let p = &mut operation.detail.progress;
    p.not_minimized_confirmed = matches!(
        confirmed.visibility,
        Some(C::NotMinimizedHere | C::NotMinimizedElsewhere)
    );
    p.above_confirmed = confirmed.above;
    p.placement_deferred = confirmed.visibility == Some(C::NotMinimizedElsewhere) && ready;
    p.input_ready = confirmed.visibility == Some(C::NotMinimizedHere) && ready;
    let success = allow_success && ready && p.not_minimized_confirmed && confirmed.above;
    let status = if success {
        Status::Success
    } else {
        bring_top_failure_status(operation)
    };
    operation.detail.reason = if success { Reason::None } else { reason };
    control::OperationResult::bring_top(status, operation.detail, confirmed, &operation.bring_top)
        .expect("Bring Top result requires genuine restoration proof and fresh current evidence")
}

fn finish_bring_top_with(
    operation: &mut control::ActiveOperation,
    host: &mut impl BringTopHost,
    reason: control::Reason,
    allow_success: bool,
) -> Result<control::OperationResult, HostError> {
    finish_bring_top_observed_with(operation, host, reason, allow_success).map(|(result, _)| result)
}

fn finish_bring_top_observed_with(
    operation: &mut control::ActiveOperation,
    host: &mut impl BringTopHost,
    reason: control::Reason,
    allow_success: bool,
) -> Result<(control::OperationResult, Option<RemoteLayerIssue>), HostError> {
    use control::{ConfirmedVisibility as C, Reason};
    if recover_top(operation) {
        let ready = recover_readiness(operation, host, true)?.is_some()
            && host.recover_input_ready()
            && operation.show.correction.is_none();
        let success = allow_success
            && ready
            && operation.detail.progress.above_confirmed
            && operation.placement.invalidation_reason().is_none()
            && !operation.show.layout_interrupted;
        if success {
            operation.stage = control::Stage::Layer;
            return Ok((
                operation
                    .recover_result(Reason::None, control::Stage::Layer)
                    .expect("Recover success requires the E1 fresh proof validator"),
                None,
            ));
        }
        let reason =
            operation
                .placement
                .invalidation_reason()
                .unwrap_or(if reason == Reason::None {
                    Reason::Unverifiable
                } else {
                    reason
                });
        return Ok((incomplete_recover(operation, reason), None));
    }
    let (mut snapshot, issue) = observe_visibility(operation, host)?;
    let mut reason = issue.unwrap_or(reason);
    let mut visibility = bring_top_confirmation(&snapshot);
    let mut ready = visibility == Some(C::NotMinimizedElsewhere)
        && host.fence_settled()
        && bring_top_workspace_preserved(operation, &snapshot);
    if visibility == Some(C::NotMinimizedHere)
        && host.noop_ready()
        && operation.show.correction.is_none()
    {
        operation.detail.reason = Reason::X11Failure;
        let placement = visibility_placement(operation, host)?;
        if let Some(issue) = validate_show_placement(operation, &placement)? {
            reason = issue;
        } else if placement
            .input
            .bounds
            .contains(placement.input.geometry.origin())
        {
            let (fresh, issue) = observe_visibility(operation, host)?;
            snapshot = fresh;
            visibility = bring_top_confirmation(&snapshot);
            if let Some(issue) = issue {
                reason = issue;
            }
            ready = visibility == Some(C::NotMinimizedHere) && host.noop_ready();
        }
    }
    let layer = operation
        .show
        .baseline
        .map(|baseline| host.qualify_layer(&snapshot, baseline));
    let above = layer == Some(Ok(ObservedLayer::Above));
    if reason == Reason::None && !(above && ready) {
        reason = match layer {
            Some(Err(issue)) => remote_layer_reason(issue),
            Some(Ok(ObservedLayer::Normal | ObservedLayer::Below)) => Reason::LayerChanged,
            _ => Reason::Unverifiable,
        };
    }
    // Workspace/layout failure cannot be converted into Success by Above alone.
    let eligible_success = allow_success
        && !operation.show.layout_interrupted
        && !matches!(
            reason,
            Reason::LayoutChanged
                | Reason::LayerChanged
                | Reason::OwnershipLost
                | Reason::Closing
                | Reason::X11Failure
        );
    Ok((
        compose_bring_top_result(
            operation,
            reason,
            control::Confirmation { visibility, above },
            ready,
            eligible_success,
        ),
        layer.and_then(Result::err),
    ))
}

fn service_bring_top_final_with(
    operation: &mut control::ActiveOperation,
    host: &mut impl BringTopHost,
    reason: control::Reason,
    allow_success: bool,
) -> Result<Option<control::OperationResult>, HostError> {
    let (result, issue) = finish_bring_top_observed_with(operation, host, reason, allow_success)?;
    if operation.bring_top.layer_finished
        && issue == Some(RemoteLayerIssue::Waiting)
        && host.now() < remote_operation_deadline(operation)
    {
        // Fresh final evidence is transitional. Wait for an event or the fixed
        // deadline; never restart the completed controller or send another request.
        Ok(None)
    } else {
        Ok(Some(result))
    }
}

fn remote_layer_reason(issue: RemoteLayerIssue) -> control::Reason {
    use control::{Reason, Visibility};
    match issue {
        RemoteLayerIssue::Waiting => Reason::ConfirmationTimeout,
        RemoteLayerIssue::Unsupported => Reason::Unsupported,
        RemoteLayerIssue::Unverifiable => Reason::Unverifiable,
        RemoteLayerIssue::WorkspaceChanged => Reason::LayoutChanged,
        RemoteLayerIssue::Unavailable(Visibility::Destroyed) => Reason::BodyDestroyed,
        RemoteLayerIssue::Unavailable(Visibility::Withdrawn) => Reason::Withdrawn,
        RemoteLayerIssue::Unavailable(_) => Reason::Unverifiable,
    }
}

fn service_bring_top_with(
    operation: &mut control::ActiveOperation,
    host: &mut impl BringTopHost,
) -> Result<Option<control::OperationResult>, HostError> {
    use control::{Reason, Stage, Status};
    if operation.stage != Stage::Layer {
        let outcome = service_visibility_stage_with(operation, host);
        let failed = matches!(
            outcome,
            Err(_) | Ok(Some(VisibilityCompletion::Failed(_, _)))
        );
        if failed
            && !recover_top(operation)
            && matches!(
                operation.show.phase,
                control::ShowPhase::EnablingInput | control::ShowPhase::InputRestored
            )
        {
            let cleanup = host.fence();
            if let Err(error) = &cleanup {
                failed!(Err, "[BRING TOP] Input safety cleanup", error);
            }
            // Retain original native failure priority, exactly as standalone Show.
            if let Err(original) = outcome {
                return Err(original);
            }
            cleanup?;
        }
        match outcome? {
            None => return Ok(None),
            Some(VisibilityCompletion::Failed(Status::Busy, reason)) => {
                if recover_top(operation) {
                    return Ok(Some(incomplete_recover(operation, Reason::Unverifiable)));
                }
                if operation.detail.progress.host_mutation_dispatched
                    || operation.show.phase != control::ShowPhase::Observe
                    || operation.bring_top.restoration_confirmed
                {
                    return finish_bring_top_with(operation, host, reason, false).map(Some);
                }
                // Busy is reserved for admission/readiness before operation work.
                operation.detail.reason = reason;
                return Ok(Some(
                    control::OperationResult::bring_top(
                        Status::Busy,
                        operation.detail,
                        control::Confirmation::default(),
                        &operation.bring_top,
                    )
                    .unwrap(),
                ));
            }
            Some(VisibilityCompletion::Failed(_, reason)) => {
                return finish_bring_top_with(operation, host, reason, false).map(Some)
            }
            Some(VisibilityCompletion::Ready(_)) => {
                if host.now() >= visibility_cutoff(operation) {
                    // A final read may confirm the whole already-achieved
                    // contract, but late readiness cannot start layer mutation.
                    return finish_bring_top_with(
                        operation,
                        host,
                        Reason::ConfirmationTimeout,
                        true,
                    )
                    .map(Some);
                }
                if recover_top(operation) {
                    if !operation.admit_recover_layer(host.now()) {
                        return finish_bring_top_with(
                            operation,
                            host,
                            Reason::ConfirmationTimeout,
                            true,
                        )
                        .map(Some);
                    }
                } else {
                    operation.stage = Stage::Layer;
                    operation.detail.stage = Stage::Layer;
                    operation.bring_top.layer_admitted = Some(host.now());
                    operation.bring_top.layer_observe = true;
                }
            }
        }
    }
    operation.bring_top.layer_observe = false;
    if operation.show.layout_interrupted {
        host.abort_above();
        return finish_bring_top_with(operation, host, Reason::LayoutChanged, false).map(Some);
    }
    if operation.bring_top.layer_finished {
        let reason = if host.now() >= remote_operation_deadline(operation) {
            Reason::ConfirmationTimeout
        } else {
            Reason::None
        };
        return service_bring_top_final_with(operation, host, reason, true);
    }
    operation.detail.reason = Reason::X11Failure;
    let (outcome, issue) = host.service_above(operation)?;
    let reason = issue.map(remote_layer_reason).unwrap_or(match outcome {
        LayerOutcome::AlreadyMatches | LayerOutcome::Confirmed => Reason::None,
        LayerOutcome::Waiting | LayerOutcome::TimedOut(_) => Reason::ConfirmationTimeout,
        LayerOutcome::Unsupported => Reason::Unsupported,
        LayerOutcome::Unverifiable => Reason::Unverifiable,
        LayerOutcome::Interrupted(_) => Reason::LayerChanged,
        LayerOutcome::Busy => Reason::Busy,
    });
    if outcome == LayerOutcome::Waiting {
        return Ok(None);
    }
    operation.bring_top.layer_finished = matches!(
        outcome,
        LayerOutcome::AlreadyMatches | LayerOutcome::Confirmed
    );
    host.abort_above();
    service_bring_top_final_with(
        operation,
        host,
        reason,
        matches!(
            outcome,
            LayerOutcome::AlreadyMatches | LayerOutcome::Confirmed | LayerOutcome::TimedOut(_)
        ),
    )
}

fn qualify_only_read(
    op: &mut control::ActiveOperation,
    atoms: LayerAtoms,
    snapshot: &x11::visibility::VisibilitySnapshot,
    count: u32,
) -> Result<ObservedLayer, RemoteLayerIssue> {
    use control::{Visibility, VisibilityBaseline};
    let observation = here_observation(snapshot);
    op.detail.layer = observation.layer;
    op.detail.visibility = observation.visibility;
    op.detail.workspace = snapshot.evidence.workspace;
    let (desktop, current_desktop) = observation
        .membership
        .ok_or(RemoteLayerIssue::Unverifiable)?;
    if desktop >= count || current_desktop >= count || *op.layer_count.get_or_insert(count) != count
    {
        return Err(RemoteLayerIssue::WorkspaceChanged);
    }
    if op.show.baseline.is_none() {
        op.show.baseline = Some(VisibilityBaseline {
            desktop,
            current_desktop,
            layer: observation.layer,
        });
        op.bring_top.minimized_at_start = observation.visibility == Visibility::Minimized;
    }
    atoms.qualify_only(
        snapshot,
        op.show.baseline.unwrap(),
        op.bring_top.minimized_at_start,
    )
}

fn service_layer_only(
    op: &mut control::ActiveOperation,
    host: &mut impl BringTopHost,
) -> Result<Option<control::OperationResult>, HostError> {
    use control::{Reason, Stage};
    op.bring_top.layer_observe = false;
    let (outcome, issue) = host.service_above(op)?;
    if outcome == LayerOutcome::Waiting {
        return Ok(None);
    }
    host.abort_above();
    let reason = issue.map(remote_layer_reason).unwrap_or(match outcome {
        LayerOutcome::Confirmed | LayerOutcome::AlreadyMatches
            if Some(op.detail.layer) == op.command.layer() && op.show.baseline.is_some() =>
        {
            Reason::None
        }
        LayerOutcome::TimedOut(_) => Reason::ConfirmationTimeout,
        LayerOutcome::Unsupported => Reason::Unsupported,
        LayerOutcome::Interrupted(_) => Reason::LayerChanged,
        _ => Reason::Unverifiable,
    });
    Ok(Some(if reason == Reason::None {
        op.detail.reason = reason;
        op.layer_success()
            .map_err(|_| "Contradictory layer result")?
    } else {
        op.layer_failure(reason, Stage::Layer)
    }))
}

fn service_remote_with(
    operation: &mut control::ActiveOperation,
    host: &mut impl BringTopHost,
) -> Result<Option<control::OperationResult>, HostError> {
    use control::Command::*;
    match operation.command {
        BringHere => Err("Bring Here requires the dedicated Here owner service".into()),
        Send | Recover => Err("Recover requires the dedicated placement owner service".into()),
        BringTop => service_bring_top_with(operation, host),
        Show | Hide => service_visibility_with(operation, host),
        LayerNormal | LayerAbove | LayerBelow => service_layer_only(operation, host),
    }
}

/// Retains marked dispatch even when the native check fails. A transitional
/// read cannot destroy a pending G1 controller; its original deadline still wins.
#[allow(clippy::too_many_arguments)]
fn service_remote_layer_with(
    layers: &mut LayerController,
    operation: &mut control::ActiveOperation,
    mut read: impl FnMut(
        &mut control::ActiveOperation,
    ) -> Result<Result<ObservedLayer, RemoteLayerIssue>, HostError>,
    support: impl FnMut() -> Result<PropertyResult<LayerSupport>, HostError>,
    mut send: impl FnMut(Mutation, &mut control::ActiveOperation, &mut bool) -> Result<bool, HostError>,
    now: impl FnMut() -> Instant,
) -> Result<(LayerOutcome, Option<RemoteLayerIssue>), HostError> {
    let admitted = operation
        .bring_top
        .layer_admitted
        .expect("Layer admission is fixed at visibility readiness");
    let outer = (admitted + layer::CONFIRMATION_TIMEOUT).min(operation.deadline);
    let issue = std::cell::Cell::new(None);
    if layers.pending().is_none() && operation.bring_top.layer_attempted {
        return Ok((LayerOutcome::Interrupted(layer::Phase::AwaitFinal), None));
    }
    let target = match operation.command {
        control::Command::LayerNormal => Layer::Normal,
        control::Command::LayerBelow => Layer::Below,
        control::Command::LayerAbove | control::Command::BringTop | control::Command::Recover => {
            Layer::Above
        }
        control::Command::Send
        | control::Command::BringHere
        | control::Command::Hide
        | control::Command::Show => return Err("No layer authority".into()),
    };
    let request = layers.pending().is_none().then_some(target);
    let operation = std::cell::RefCell::new(operation);
    let result = service_qualified_layer_with(
        layers,
        request,
        Some(outer),
        true,
        || {
            let result = read(&mut operation.borrow_mut())?;
            issue.set(result.as_ref().err().copied());
            Ok(result)
        },
        support,
        |mutation| {
            let mut operation = operation.borrow_mut();
            operation.bring_top.layer_attempted = true;
            let mut dispatched = false;
            let result = send(mutation, &mut operation, &mut dispatched);
            operation.bring_top.layer_dispatched |= dispatched;
            operation.detail.progress.host_mutation_dispatched |= dispatched;
            operation.bring_top.layer_checked |= matches!(result, Ok(true));
            result
        },
        now,
    );
    result.map(|outcome| (outcome, issue.get()))
}

struct NativeVisibility<'a, C> {
    conn: &'a C,
    root: u32,
    atoms: &'a x11::visibility::VisibilityAtoms,
    layout_atoms: &'a x11::monitors::LayoutAtoms,
    selected_monitor: u32,
    window: &'a mut ManagedProbeWindow,
    runtime: &'a mut ProbeRuntime,
    bounds: &'a mut crate::geometry::ValidOriginBounds,
    area: &'a mut crate::geometry::Rect,
    recover_owner: Option<(u32, u32)>, // borrowed selection / admitted control XID
}

/// Strict D2.1 evidence. Ordinary invalid evidence is deliberately separate
/// from the outer, fatal native acquisition error.
struct HereEvidence {
    layout: Result<control::DestinationIdentity, x11::monitors::destination::DestinationError>,
    observation: control::HereObservation,
    snapshot: x11::visibility::VisibilitySnapshot,
}

/// Here owner service with no Show, layer, activation, resize, or current-desktop operation.
trait BringHereHost {
    fn restoration_allowed(&mut self) -> Result<bool, HostError> {
        Ok(true)
    }
    fn now(&self) -> Instant;
    fn owned(&mut self) -> Result<bool, HostError>;
    fn live(&self) -> bool;
    fn selected_evidence(&mut self, destination: u32) -> Result<HereEvidence, HostError> {
        self.evidence(destination)
    }
    fn evidence(&mut self, destination: u32) -> Result<HereEvidence, HostError>;
    fn placement_busy(&self) -> bool;
    fn input_active(&self) -> bool;
    fn visible_ready(&self) -> bool;
    fn fence_settled(&self) -> bool;
    fn fence(&mut self) -> Result<(), HostError>;
    fn abort_recovery_layer(&mut self) {}
    fn desktop(
        &mut self,
        destination: u32,
        deadline: Instant,
        dispatched: &mut bool,
    ) -> Result<bool, HostError>;
    fn geometry(&mut self) -> Result<geometry::Rect, HostError>;
    fn restrict_automatic_correction(&mut self);
    fn correct(
        &mut self,
        target: Point,
        deadline: Instant,
        dispatched: &mut bool,
    ) -> Result<Option<Instant>, HostError>;
    fn enable(
        &mut self,
        evidence: &HereEvidence,
        geometry: geometry::Rect,
        deadline: Instant,
    ) -> Result<bool, HostError>;
}

fn here_destination_reason(
    error: &x11::monitors::destination::DestinationError,
) -> control::Reason {
    use x11::monitors::destination::DestinationError;
    match error {
        DestinationError::Changed => control::Reason::LayoutChanged,
        DestinationError::UnsupportedViewport => control::Reason::Unsupported,
        DestinationError::Unverifiable(_) => control::Reason::Unverifiable,
    }
}

/// Function outcome only; the existing ActiveOperation remains the sole owner.
#[derive(Debug, Clone, Copy)]
enum HereCompletion {
    Ready(control::Confirmation),
    Incomplete(control::Reason),
    Busy,
}

/// Borrowed access to the same body's existing Show/layer mechanisms.
trait RecoverHost: BringHereHost {
    type Top: BringTopHost;
    fn top(&mut self) -> &mut Self::Top;
}

fn incomplete_recover(
    operation: &mut control::ActiveOperation,
    reason: control::Reason,
) -> control::OperationResult {
    operation.placement.invalidate_here(reason);
    let dispatched = operation.detail.progress.host_mutation_dispatched;
    operation.detail = control::preflight_detail(reason, operation.stage);
    operation.detail.progress.host_mutation_dispatched = dispatched;
    operation
        .recover_result(reason, operation.stage)
        .expect("Incomplete Recover retains only independently confirmed history")
}

/// Internal composition uses the same D4.1 safety/history policy as Here.
/// Both production admission guards remain closed through E3.
fn service_recover_with(
    operation: &mut control::ActiveOperation,
    host: &mut impl RecoverHost,
) -> Result<Option<control::OperationResult>, HostError> {
    let outcome = step_recover_with(operation, host);
    finalize_bring_here_with(operation, host, outcome)
}

fn step_recover_with(
    operation: &mut control::ActiveOperation,
    host: &mut impl RecoverHost,
) -> Result<Option<control::OperationResult>, HostError> {
    if operation.command != control::Command::Recover {
        return Err("Internal Recover requires its original request identity".into());
    }
    if operation.recover_phase == control::RecoverPhase::Here {
        match step_bring_here_with(operation, host)? {
            None => return Ok(None),
            Some(HereCompletion::Ready(confirmed)) => {
                if !host.owned()? {
                    return Ok(Some(incomplete_recover(
                        operation,
                        control::Reason::OwnershipLost,
                    )));
                }
                if !operation.handoff_recover_top(host.now(), operation.detail, confirmed) {
                    return Ok(Some(incomplete_recover(
                        operation,
                        control::Reason::ConfirmationTimeout,
                    )));
                }
                if operation.placement.correction().is_some() {
                    host.restrict_automatic_correction();
                }
            }
            Some(HereCompletion::Incomplete(reason)) => {
                return Ok(Some(incomplete_recover(operation, reason)));
            }
            Some(HereCompletion::Busy) => {
                return Ok(Some(
                    control::OperationResult::placement(
                        control::Command::Recover,
                        control::Status::Busy,
                        control::preflight_detail(control::Reason::Busy, control::Stage::Preflight),
                        control::Confirmation::default(),
                        &operation.placement,
                    )
                    .expect("Unstarted Recover cannot take existing placement ownership"),
                ));
            }
        }
    }
    // The handoff is immediately actionable; no new notification is needed.
    service_bring_top_with(operation, host.top())
}

fn here_cutoff(operation: &control::ActiveOperation) -> Instant {
    operation.here_cutoff().unwrap_or(operation.deadline)
}

fn stop_here(operation: &mut control::ActiveOperation, reason: control::Reason) -> HereCompletion {
    operation.stage = control::Stage::Shutdown;
    incomplete_here(operation, reason)
}

fn standalone_here_result(
    operation: &mut control::ActiveOperation,
    completion: HereCompletion,
) -> control::OperationResult {
    match completion {
        HereCompletion::Ready(confirmed) => operation
            .placement
            .here_result(operation.detail, confirmed)
            .expect("Here Success requires complete fresh placement/input proof"),
        HereCompletion::Incomplete(reason) => {
            operation.detail.reason = reason;
            operation
                .placement
                .here_result(operation.detail, control::Confirmation::default())
                .expect("Incomplete Here clears current claims and retains genuine history")
        }
        HereCompletion::Busy if operation.command == control::Command::Send => {
            control::OperationResult::send_busy()
        }
        HereCompletion::Busy => control::OperationResult::placement(
            control::Command::BringHere,
            control::Status::Busy,
            control::preflight_detail(control::Reason::Busy, control::Stage::Preflight),
            control::Confirmation::default(),
            &operation.placement,
        )
        .expect("Unstarted Here does not steal existing placement ownership"),
    }
}

fn read_here(
    operation: &mut control::ActiveOperation,
    host: &mut impl BringHereHost,
) -> Result<(HereEvidence, control::HereDecision), HostError> {
    let evidence = if operation.command == control::Command::Send {
        let evidence = host.selected_evidence(operation.placement.destination_desktop)?;
        if !host.owned()? || !host.live() {
            let reason = if host.live() {
                control::Reason::OwnershipLost
            } else {
                control::Reason::BodyDestroyed
            };
            return Ok((evidence, operation.placement.invalidate_here(reason)));
        }
        evidence
    } else {
        host.evidence(operation.placement.destination_desktop)?
    };
    let layout = destination_evidence(&evidence);
    let decision = if operation.command == control::Command::Recover {
        let stage = operation.stage;
        let decision = operation.observe_recover_here(layout, evidence.observation);
        if stage == control::Stage::Geometry {
            operation.stage = stage;
            operation.detail.stage = stage;
        }
        decision
    } else {
        operation
            .placement
            .observe_here(layout, evidence.observation)
    };
    Ok((evidence, decision))
}

/// Ownership queries are synchronous too. Recover revalidates the complete
/// identity after them, immediately before consuming each mutation allowance.
fn guard_recover_here(
    operation: &mut control::ActiveOperation,
    host: &mut impl BringHereHost,
    expected: control::HereDecision,
    geometry: Option<geometry::Rect>,
) -> Result<Option<control::Reason>, HostError> {
    if !matches!(
        operation.command,
        control::Command::Recover | control::Command::Send
    ) {
        return Ok(None);
    }
    let (_, decision) = read_here(operation, host)?;
    if !host.owned()? {
        operation
            .placement
            .invalidate_here(control::Reason::OwnershipLost);
        return Ok(Some(control::Reason::OwnershipLost));
    }
    if decision != expected {
        return Ok(Some(match decision {
            control::HereDecision::Invalid(reason) => reason,
            _ => control::Reason::Unverifiable,
        }));
    }
    if let Some(actual) = geometry {
        if !operation
            .placement
            .confirm_here_geometry(actual.origin(), actual.size())
        {
            return Ok(Some(control::Reason::Unverifiable));
        }
    }
    Ok(None)
}

fn incomplete_here(
    operation: &mut control::ActiveOperation,
    reason: control::Reason,
) -> HereCompletion {
    operation.placement.invalidate_here(reason);
    let dispatched = operation.detail.progress.host_mutation_dispatched;
    operation.detail = control::preflight_detail(reason, operation.stage);
    operation.detail.progress.host_mutation_dispatched = dispatched;
    HereCompletion::Incomplete(reason)
}

fn complete_here(
    operation: &mut control::ActiveOperation,
    evidence: &HereEvidence,
    input_ready: bool,
) -> HereCompletion {
    use control::{ConfirmedVisibility, GeometryProof, LayerObservation, Visibility};
    let minimized = evidence.observation.visibility == Visibility::Minimized;
    let remote = operation.placement.remote_target();
    let above = operation.command != control::Command::Send
        && !minimized
        && evidence.observation.layer == LayerObservation::Above;
    operation.detail = control::Detail {
        visibility: evidence.observation.visibility,
        workspace: if remote {
            control::Workspace::Other
        } else {
            control::Workspace::Current
        },
        layer: evidence.observation.layer,
        progress: control::Progress {
            host_mutation_dispatched: operation.detail.progress.host_mutation_dispatched,
            not_minimized_confirmed: !minimized,
            above_confirmed: above,
            placement_deferred: operation.placement.proof.current.geometry
                == GeometryProof::Deferred,
            input_ready,
        },
        placement: operation.placement.proof,
        ..control::preflight_detail(control::Reason::None, operation.stage)
    };
    HereCompletion::Ready(control::Confirmation {
        visibility: Some(if minimized {
            ConfirmedVisibility::Minimized
        } else if remote {
            ConfirmedVisibility::NotMinimizedElsewhere
        } else {
            ConfirmedVisibility::NotMinimizedHere
        }),
        above,
    })
}

/// Read-only final visible proof brackets actual geometry with fresh strict
/// evidence. Neither checked ConfigureWindow nor SHAPE acknowledgment supplies
/// this proof. Used by safe no-op, restored input, and expiry finalization.
fn verify_here_visible(
    operation: &mut control::ActiveOperation,
    host: &mut impl BringHereHost,
) -> Result<HereCompletion, HostError> {
    use control::{HereDecision, Reason, Visibility};
    let (_, before) = read_here(operation, host)?;
    if let HereDecision::Invalid(reason) = before {
        return Ok(incomplete_here(operation, reason));
    }
    if before != HereDecision::Destination || !host.visible_ready() {
        return Ok(incomplete_here(operation, Reason::Unverifiable));
    }
    let actual = host.geometry()?;
    let (fresh, after) = read_here(operation, host)?;
    if let HereDecision::Invalid(reason) = after {
        return Ok(incomplete_here(operation, reason));
    }
    if after != HereDecision::Destination
        || fresh.observation.visibility != Visibility::NotMinimizedHere
        || !host.visible_ready()
        || !operation
            .placement
            .confirm_here_geometry(actual.origin(), actual.size())
    {
        return Ok(incomplete_here(operation, Reason::Unverifiable));
    }
    if !host.owned()? {
        return Ok(stop_here(operation, Reason::OwnershipLost));
    }
    if matches!(
        operation.command,
        control::Command::Recover | control::Command::Send
    ) {
        let (fresh, decision) = read_here(operation, host)?;
        if let HereDecision::Invalid(reason) = decision {
            return Ok(incomplete_here(operation, reason));
        }
        if decision != HereDecision::Destination
            || !host.visible_ready()
            || !operation
                .placement
                .confirm_here_geometry(actual.origin(), actual.size())
        {
            return Ok(incomplete_here(operation, Reason::Unverifiable));
        }
        return Ok(complete_here(operation, &fresh, true));
    }
    Ok(complete_here(operation, &fresh, true))
}

/// No loops/polling: immediate safety phases are bounded, then observation is
/// driven by notifications or the earliest fixed deadline.
fn step_bring_here_with(
    operation: &mut control::ActiveOperation,
    host: &mut impl BringHereHost,
) -> Result<Option<HereCompletion>, HostError> {
    use control::{HereDecision as D, HerePhase as P, Reason as R, Stage, Visibility as V};
    if !host.owned()? {
        return Ok(Some(stop_here(operation, R::OwnershipLost)));
    }
    if !host.live() {
        return Ok(Some(stop_here(operation, R::BodyDestroyed)));
    }
    if operation.placement.here_phase() == P::Observe && host.placement_busy() {
        operation.stage = Stage::Preflight;
        return Ok(Some(HereCompletion::Busy));
    }
    let (mut evidence, mut decision) = read_here(operation, host)?;
    if let D::Invalid(reason) = decision {
        return Ok(Some(incomplete_here(operation, reason)));
    }
    operation.stage = match operation.placement.here_phase() {
        P::Geometry | P::EnablingInput | P::InputRestored => Stage::Geometry,
        _ => Stage::Placement,
    };
    if decision == D::Pending
        && operation
            .placement
            .correction()
            .is_some_and(|(_, dl)| host.now() >= dl)
    {
        return Ok(Some(incomplete_here(operation, R::ConfirmationTimeout)));
    }
    // At phase expiry there is only this bounded final read (plus geometry for
    // already enabled input). No mutation authority is renewed by a late read.
    if host.now() >= here_cutoff(operation) {
        if decision == D::Destination {
            if (evidence.observation.visibility == V::Minimized
                || operation.placement.remote_target())
                && host.fence_settled()
                && operation.placement.defer_here_geometry()
            {
                if !host.owned()? {
                    return Ok(Some(stop_here(operation, R::OwnershipLost)));
                }
                if matches!(
                    operation.command,
                    control::Command::Recover | control::Command::Send
                ) {
                    let (fresh, decision) = read_here(operation, host)?;
                    if let D::Invalid(reason) = decision {
                        return Ok(Some(incomplete_here(operation, reason)));
                    }
                    if decision != D::Destination
                        || !host.fence_settled()
                        || !operation.placement.defer_here_geometry()
                    {
                        return Ok(Some(incomplete_here(operation, R::Unverifiable)));
                    }
                    return Ok(Some(complete_here(operation, &fresh, false)));
                }
                return Ok(Some(complete_here(operation, &evidence, false)));
            }
            if host.visible_ready() {
                return verify_here_visible(operation, host).map(Some);
            }
        }
        return Ok(Some(incomplete_here(operation, R::ConfirmationTimeout)));
    }
    if operation.placement.here_phase() == P::Observe {
        if decision == D::Destination
            && evidence.observation.visibility == V::NotMinimizedHere
            && host.visible_ready()
        {
            let actual = host.geometry()?;
            if operation
                .placement
                .confirm_here_geometry(actual.origin(), actual.size())
            {
                return verify_here_visible(operation, host).map(Some);
            }
        }
        if host.now() >= here_cutoff(operation) {
            return Ok(Some(incomplete_here(operation, R::ConfirmationTimeout)));
        }
        if !host.owned()? {
            return Ok(Some(stop_here(operation, R::OwnershipLost)));
        }
        if host.now() >= here_cutoff(operation) {
            return Ok(Some(incomplete_here(operation, R::ConfirmationTimeout)));
        }
        if !host.fence_settled() {
            operation.detail.reason = R::ReleaseFailed;
            host.fence()?;
        }
        if !host.fence_settled() {
            return Ok(Some(incomplete_here(operation, R::ReleaseFailed)));
        }
        assert!(operation.placement.here_fenced());
        (evidence, decision) = read_here(operation, host)?;
        if let D::Invalid(reason) = decision {
            return Ok(Some(incomplete_here(operation, reason)));
        }
        if operation.placement.baseline.unwrap().desktop != operation.placement.destination_desktop
        {
            // The fresh pre-send round must still prove the original body,
            // including preservation. Transitional evidence grants no send.
            if decision != D::Original {
                if decision == D::Pending && host.now() < here_cutoff(operation) {
                    return Ok(None);
                }
                return Ok(Some(incomplete_here(operation, R::LayoutChanged)));
            }
        }
    }
    if operation.placement.here_phase() == P::Fenced
        && operation.placement.baseline.unwrap().desktop != operation.placement.destination_desktop
    {
        if decision == D::Pending && host.now() < here_cutoff(operation) {
            return Ok(None);
        }
        if !host.owned()? {
            return Ok(Some(stop_here(operation, R::OwnershipLost)));
        }
        if let Some(reason) = guard_recover_here(operation, host, D::Original, None)? {
            return Ok(Some(incomplete_here(operation, reason)));
        }
        if !host.fence_settled() || !operation.consume_here_desktop_attempt(host.now()) {
            return Ok(Some(incomplete_here(operation, R::ConfirmationTimeout)));
        }
        let mut dispatched = false;
        let transport = host.desktop(
            operation.placement.destination_desktop,
            here_cutoff(operation),
            &mut dispatched,
        );
        operation.detail.progress.host_mutation_dispatched |= dispatched;
        operation
            .placement
            .record_here_desktop_transport(dispatched, matches!(transport, Ok(true)));
        return match transport? {
            true => Ok(None), // drain WM evidence before observing again
            false => Ok(Some(incomplete_here(operation, R::ConfirmationTimeout))),
        };
    }
    if decision != D::Destination {
        return Ok(None);
    }
    if operation.placement.baseline.unwrap().minimized || operation.placement.remote_target() {
        // No geometry query, correction, map, hidden mutation, or enable here.
        let (fresh, final_decision) = read_here(operation, host)?;
        if let D::Invalid(reason) = final_decision {
            return Ok(Some(incomplete_here(operation, reason)));
        }
        if final_decision == D::Destination
            && host.fence_settled()
            && operation.placement.defer_here_geometry()
        {
            if !host.owned()? {
                return Ok(Some(stop_here(operation, R::OwnershipLost)));
            }
            if matches!(
                operation.command,
                control::Command::Recover | control::Command::Send
            ) {
                let (fresh, decision) = read_here(operation, host)?;
                if let D::Invalid(reason) = decision {
                    return Ok(Some(incomplete_here(operation, reason)));
                }
                if decision != D::Destination
                    || !host.fence_settled()
                    || !operation.placement.defer_here_geometry()
                {
                    return Ok(Some(incomplete_here(operation, R::Unverifiable)));
                }
                return Ok(Some(complete_here(operation, &fresh, false)));
            }
            return Ok(Some(complete_here(operation, &fresh, false)));
        }
        return Ok(None);
    }
    if evidence.observation.visibility != V::NotMinimizedHere {
        return Ok(None);
    }
    if matches!(
        operation.placement.here_phase(),
        P::Fenced | P::AwaitDestination
    ) {
        assert!(operation.placement.begin_here_geometry());
    }
    operation.stage = Stage::Geometry;
    let actual = host.geometry()?;
    // Discard geometry permission unless the complete fresh evidence bracket
    // still agrees. This also clears old current proof while retaining history.
    (evidence, decision) = read_here(operation, host)?;
    if let D::Invalid(reason) = decision {
        return Ok(Some(incomplete_here(operation, reason)));
    }
    if decision != D::Destination || evidence.observation.visibility != V::NotMinimizedHere {
        if operation
            .placement
            .correction()
            .is_some_and(|(_, dl)| host.now() >= dl)
        {
            return Ok(Some(incomplete_here(operation, R::ConfirmationTimeout)));
        }
        return Ok(None);
    }
    let layout = operation.placement.layout().unwrap();
    if actual.size() != layout.body_size {
        return Ok(Some(incomplete_here(operation, R::Unverifiable)));
    }
    if !operation
        .placement
        .confirm_here_geometry(actual.origin(), actual.size())
    {
        if let Some((_, deadline)) = operation.placement.correction() {
            return if host.now() >= deadline {
                Ok(Some(incomplete_here(operation, R::Unverifiable)))
            } else {
                Ok(None)
            };
        }
        if !host.owned()? {
            return Ok(Some(stop_here(operation, R::OwnershipLost)));
        }
        if let Some(reason) = guard_recover_here(operation, host, D::Destination, None)? {
            return Ok(Some(incomplete_here(operation, reason)));
        }
        let target = layout.valid_origins.clamp(actual.origin());
        if !host.fence_settled() || !operation.consume_here_correction(target, host.now()) {
            return Ok(Some(incomplete_here(operation, R::ConfirmationTimeout)));
        }
        // Consume runtime's automatic budget before even a failing native call.
        host.restrict_automatic_correction();
        let mut dispatched = false;
        let correction = host.correct(target, here_cutoff(operation), &mut dispatched);
        operation.detail.progress.host_mutation_dispatched |= dispatched;
        return match correction? {
            Some(_) => Ok(None), // D1's earlier immutable deadline governs
            None => Ok(Some(incomplete_here(operation, R::ConfirmationTimeout))),
        };
    }
    if !host.owned()? {
        return Ok(Some(stop_here(operation, R::OwnershipLost)));
    }
    if let Some(reason) = guard_recover_here(operation, host, D::Destination, Some(actual))? {
        return Ok(Some(incomplete_here(operation, reason)));
    }
    if !host.restoration_allowed()? {
        return Ok(Some(incomplete_here(operation, R::Unverifiable)));
    }
    if !host.fence_settled() || !operation.consume_here_input_enable(host.now()) {
        return Ok(Some(incomplete_here(operation, R::ConfirmationTimeout)));
    }
    // Attempt consumed before checked SHAPE. The wrapper re-fences even when a
    // failing check may already have enabled native input.
    if !host.enable(&evidence, actual, here_cutoff(operation))? {
        let reason = if host.restoration_allowed()? {
            R::ConfirmationTimeout
        } else {
            R::Unverifiable
        };
        return Ok(Some(incomplete_here(operation, reason)));
    }
    assert!(operation.here_input_restored());
    verify_here_visible(operation, host).map(Some)
}

/// Preserve the exact primary native error through final observation/cleanup.
/// Committing fatal teardown precedes the bounded history-only read: no later
/// snapshot can reconstruct Success for an owner that is already terminating.
fn service_bring_here_with(
    operation: &mut control::ActiveOperation,
    host: &mut impl BringHereHost,
) -> Result<Option<control::OperationResult>, HostError> {
    let outcome = step_bring_here_with(operation, host)
        .map(|outcome| outcome.map(|completion| standalone_here_result(operation, completion)));
    finalize_bring_here_with(operation, host, outcome)
}

/// Shared D3 safety/history policy for host-method and external native failures.
/// An externally supplied error enters before invalidation/cleanup, exactly as
/// an error raised by the Here step. There is no second fatal policy.
fn finalize_bring_here_with(
    operation: &mut control::ActiveOperation,
    host: &mut impl BringHereHost,
    mut outcome: Result<Option<control::OperationResult>, HostError>,
) -> Result<Option<control::OperationResult>, HostError> {
    if outcome.is_err() {
        operation
            .here_shutdown(control::Reason::X11Failure)
            .unwrap();
    }
    let failed = match &outcome {
        Err(_) => true,
        Ok(Some(result)) => !matches!(
            result.status(),
            control::Status::Success | control::Status::Busy
        ),
        Ok(None) => false,
    };
    let recover = operation.command == control::Command::Recover;
    if failed
        && operation.command == control::Command::Send
        && operation.placement.correction().is_some()
    {
        host.restrict_automatic_correction();
    }
    let ownership_lost = (recover || operation.command == control::Command::Send)
        && operation.placement.invalidation_reason() == Some(control::Reason::OwnershipLost);
    if failed && recover {
        host.abort_recovery_layer();
    }
    if failed
        && !ownership_lost
        && host.live()
        && operation.placement.baseline.is_some()
        && (host.input_active()
            || if recover {
                !host.fence_settled()
            } else {
                matches!(
                    operation.placement.here_phase(),
                    control::HerePhase::EnablingInput | control::HerePhase::InputRestored
                )
            })
    {
        if operation.placement.correction().is_some() {
            host.restrict_automatic_correction();
        }
        let cleanup = host
            .owned()
            .and_then(|owned| if owned { host.fence() } else { Ok(()) });
        if let Err(error) = cleanup {
            failed!(Err, "[HERE] Input safety cleanup", &error);
            if outcome.is_ok() {
                outcome = Err(error);
            }
        }
    }
    if let Err(original) = outcome {
        operation
            .placement
            .invalidate_here(control::Reason::X11Failure);
        if (operation.detail.progress.host_mutation_dispatched
            || (recover && operation.placement.baseline.is_some()))
            && !ownership_lost
            && host.live()
            && host.owned().unwrap_or(false)
        {
            let history = if recover_top(operation) {
                host.evidence(operation.placement.destination_desktop)
                    .map(|evidence| {
                        operation.observe_recover_top(
                            destination_evidence(&evidence),
                            evidence.observation,
                        );
                    })
            } else {
                read_here(operation, host).map(|_| ())
            };
            if let Err(error) = history {
                loud!(
                    Err,
                    "[PLACEMENT] Final history observation after native failure: {error}"
                );
            }
        }
        operation
            .here_shutdown(control::Reason::X11Failure)
            .unwrap();
        return Err(original);
    }
    outcome
}

/// Internal owner completion seam: caller disappearance does not cancel work;
/// terminal send failure clears active exactly once and never undoes progress.
fn service_here_owner_with(
    active: &mut Option<control::ActiveOperation>,
    host: &mut impl BringHereHost,
    reply: impl FnOnce(control::OperationResult) -> Result<(), HostError>,
) -> Result<(), HostError> {
    service_placement_owner_with(active, host, reply, service_bring_here_with)
}

fn service_recover_owner_with(
    active: &mut Option<control::ActiveOperation>,
    host: &mut impl RecoverHost,
    reply: impl FnOnce(control::OperationResult) -> Result<(), HostError>,
) -> Result<(), HostError> {
    service_placement_owner_with(active, host, reply, service_recover_with)
}

/// Dispatch the borrowed public placement slot without entering legacy visibility.
fn service_admitted_placement_with(
    active: &mut Option<control::ActiveOperation>,
    host: &mut impl RecoverHost,
    reply: impl FnMut(control::OperationResult) -> Result<(), HostError>,
) -> Result<(), HostError> {
    use control::Command::*;
    match active.as_ref().map(|op| op.command) {
        None => Ok(()),
        Some(Recover) => service_recover_owner_with(active, host, reply),
        Some(Send | BringHere) => service_here_owner_with(active, host, reply),
        Some(Show | Hide | BringTop | LayerAbove | LayerNormal | LayerBelow) => {
            Err("Not a placement operation".into())
        }
    }
}

fn service_placement_owner_with<H: BringHereHost>(
    active: &mut Option<control::ActiveOperation>,
    host: &mut H,
    reply: impl FnOnce(control::OperationResult) -> Result<(), HostError>,
    service: impl FnOnce(
        &mut control::ActiveOperation,
        &mut H,
    ) -> Result<Option<control::OperationResult>, HostError>,
) -> Result<(), HostError> {
    let Some(operation) = active.as_mut() else {
        return Ok(());
    };
    if !remote_service_due(operation, host.now()) {
        return Ok(());
    }
    let outcome = service(operation, host);
    complete_here_owner_with(active, outcome, reply)
}

/// External fatal teardown bypasses scheduling, never the D3 finalizer. Leave
/// legacy commands and an already-cleared slot untouched, including the error.
fn fail_here_owner_with(
    active: &mut Option<control::ActiveOperation>,
    host: &mut impl BringHereHost,
    reply: impl FnOnce(control::OperationResult) -> Result<(), HostError>,
    original: HostError,
) -> Result<(), HostError> {
    let Some(operation) = active.as_mut().filter(|operation| {
        matches!(
            operation.command,
            control::Command::BringHere | control::Command::Recover | control::Command::Send
        )
    }) else {
        return Err(original);
    };
    if matches!(
        operation.command,
        control::Command::Recover | control::Command::Send
    ) && original.is::<x11::control::OwnershipLost>()
    {
        if operation.command == control::Command::Recover {
            host.abort_recovery_layer();
        }
        let result = operation
            .here_shutdown(control::Reason::OwnershipLost)
            .unwrap();
        // Proven transport loss is the same ordinary lifecycle outcome as the
        // scheduler's mismatch. Reuse terminal clearing, without native cleanup
        // or a history acquisition against the replacement selection owner.
        let _ = complete_here_owner_with(active, Ok(Some(result)), reply);
        return Err(original);
    }
    let outcome = finalize_bring_here_with(operation, host, Err(original));
    complete_here_owner_with(active, outcome, reply)
}

/// Both service and external failure paths attempt one reply, clear the same
/// slot, and preserve the original native error over a terminal-send failure.
fn complete_here_owner_with(
    active: &mut Option<control::ActiveOperation>,
    outcome: Result<Option<control::OperationResult>, HostError>,
    reply: impl FnOnce(control::OperationResult) -> Result<(), HostError>,
) -> Result<(), HostError> {
    let operation = active.as_mut().expect("Here owner checked the active slot");
    let (result, primary) = match outcome {
        Ok(None) => return Ok(()),
        Ok(Some(result)) => {
            // Losing the selection ends the owner run after its one reply;
            // ordinary local services must not resume against a replacement.
            let primary: Option<HostError> =
                (result.detail().reason == control::Reason::OwnershipLost).then(|| {
                    if operation.command == control::Command::Recover {
                        "Control selection ownership lost during Recover".into()
                    } else if operation.command == control::Command::Send {
                        "Control selection ownership lost during Send".into()
                    } else {
                        "Control selection ownership lost during Bring Here".into()
                    }
                });
            (result, primary)
        }
        Err(error) => (fatal_placement_result(operation), Some(error)),
    };
    *active = None;
    let sent = reply(result);
    match primary {
        Some(error) => {
            if let Err(reply) = sent {
                failed!(Err, "[HERE] Terminal reply after failure", &reply);
            }
            Err(error)
        }
        None => sent,
    }
}

/// Fatal native failure has priority over an earlier ordinary invalidation.
/// Preserve the pure record's failure latch; adapt only the terminal diagnostic.
fn fatal_placement_result(operation: &mut control::ActiveOperation) -> control::OperationResult {
    let shutdown = operation
        .here_shutdown(control::Reason::X11Failure)
        .unwrap();
    if operation.command != control::Command::Recover {
        return shutdown;
    }
    let mut detail = shutdown.detail();
    detail.reason = control::Reason::X11Failure;
    operation.detail = detail;
    control::OperationResult::placement(
        control::Command::Recover,
        shutdown.status(),
        detail,
        control::Confirmation::default(),
        &operation.placement,
    )
    .expect("Fatal Recover retains history with no current proof")
}

/// Borrows the existing runtime/resources; owns no request or controller.
struct NativeHere<'a, 'b, C> {
    visibility: &'a mut NativeVisibility<'b, C>,
    selection: u32,
    control_xid: u32,
}

impl<C: Connection> BringHereHost for NativeHere<'_, '_, C> {
    fn restoration_allowed(&mut self) -> Result<bool, HostError> {
        self.visibility.restoration_allowed()
    }
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn owned(&mut self) -> Result<bool, HostError> {
        use x11rb::protocol::xproto::ConnectionExt;
        Ok(self
            .visibility
            .conn
            .get_selection_owner(self.selection)?
            .reply()?
            .owner
            == self.control_xid)
    }
    fn live(&self) -> bool {
        self.visibility.runtime.body != BodyAvailability::Destroyed
    }
    fn evidence(&mut self, destination: u32) -> Result<HereEvidence, HostError> {
        self.visibility.here_observe(destination, false)
    }
    fn selected_evidence(&mut self, destination: u32) -> Result<HereEvidence, HostError> {
        self.visibility.here_observe(destination, true)
    }
    fn placement_busy(&self) -> bool {
        self.visibility.runtime.correction.is_some()
    }
    fn input_active(&self) -> bool {
        !self.visibility.runtime.input_fence.blocked
    }
    fn visible_ready(&self) -> bool {
        here_runtime_ready(self.visibility.runtime, self.visibility.window)
    }
    fn fence_settled(&self) -> bool {
        self.visibility.runtime.visibility_dispatch_eligible()
    }
    fn fence(&mut self) -> Result<(), HostError> {
        self.visibility.fence()
    }
    fn abort_recovery_layer(&mut self) {
        self.visibility.abort_above();
    }
    fn desktop(
        &mut self,
        destination: u32,
        deadline: Instant,
        dispatched: &mut bool,
    ) -> Result<bool, HostError> {
        let h = &mut self.visibility;
        request_here_desktop(
            h.conn,
            h.runtime,
            h.root,
            h.window.window,
            h.atoms.desktop,
            destination,
            deadline,
            dispatched,
        )
    }
    fn geometry(&mut self) -> Result<geometry::Rect, HostError> {
        let v = &mut self.visibility;
        v.runtime.look_at_window(v.window, v.conn, v.root)
    }
    fn restrict_automatic_correction(&mut self) {
        self.visibility
            .runtime
            .input_fence
            .automatic_correction_blocked = true;
    }
    fn correct(
        &mut self,
        target: Point,
        deadline: Instant,
        dispatched: &mut bool,
    ) -> Result<Option<Instant>, HostError> {
        self.visibility.here_correct(target, deadline, dispatched)
    }
    fn enable(
        &mut self,
        evidence: &HereEvidence,
        actual: geometry::Rect,
        deadline: Instant,
    ) -> Result<bool, HostError> {
        let layout = evidence
            .layout
            .as_ref()
            .expect("Fresh accepted Here layout gates enable");
        let h = &mut self.visibility;
        h.runtime
            .observe_routine_bounds(*h.bounds, layout.valid_origins);
        *h.bounds = layout.valid_origins;
        *h.area = layout.usable_area;
        let input = InputPlacement {
            selected_monitor: h.selected_monitor,
            observed_monitor: layout.monitor_name,
            geometry: actual,
            bounds: layout.valid_origins,
        };
        h.enable(&evidence.snapshot, &input, Some(deadline))
    }
}

impl<'b, C: Connection> RecoverHost for NativeHere<'_, 'b, C> {
    type Top = NativeVisibility<'b, C>;
    fn top(&mut self) -> &mut Self::Top {
        self.visibility.recover_owner = Some((self.selection, self.control_xid));
        self.visibility
    }
}

fn here_runtime_ready(runtime: &ProbeRuntime, window: &ManagedProbeWindow) -> bool {
    runtime.body_input_ready()
        && runtime.pending_map_input.is_none()
        && runtime.input_obligations_settled()
        && window.in_flight_moves.is_empty()
}

fn here_observation(snapshot: &x11::visibility::VisibilitySnapshot) -> control::HereObservation {
    use control::{Capability, Evidence};
    let membership = snapshot.observation.as_ref().and_then(|observation| {
        if snapshot.evidence.destroyed
            || !snapshot.evidence.coherent
            || snapshot.evidence.capability != Capability::Supported
        {
            return None;
        }
        match (observation.desktop, observation.current_desktop) {
            (Evidence::Readable(body), Evidence::Readable(current))
                if body != u32::MAX && current != u32::MAX =>
            {
                Some((body, current))
            }
            _ => None,
        }
    });
    // Membership is independent of visibility readiness and layout validity.
    // D1 checks range/current against the strict layout before baseline/readiness;
    // independently trustworthy membership can retain history after layout loss.
    control::HereObservation {
        membership,
        visibility: snapshot.candidate.visibility,
        layer: snapshot.layer,
    }
}

fn here_evidence_with(
    mut layout: impl FnMut() -> Result<
        Result<control::DestinationIdentity, x11::monitors::destination::DestinationError>,
        HostError,
    >,
    observe: impl FnOnce() -> Result<x11::visibility::VisibilitySnapshot, HostError>,
) -> Result<HereEvidence, HostError> {
    use x11::monitors::destination::DestinationError;
    let before = layout()?;
    let snapshot = observe()?;
    let after = layout()?;
    let layout = match (before, after) {
        (Ok(before), Ok(after)) if before == after => Ok(after),
        (Ok(_), Ok(_)) => Err(DestinationError::Changed),
        (Err(error), _) | (_, Err(error)) => Err(error),
    };
    Ok(HereEvidence {
        layout,
        observation: here_observation(&snapshot),
        snapshot,
    })
}

impl<C: Connection> NativeVisibility<'_, C> {
    fn here_observe(
        &mut self,
        frozen_destination: u32,
        explicit: bool,
    ) -> Result<HereEvidence, HostError> {
        use x11::monitors::destination::query_target_layout;
        let (conn, root, atoms, selected) = (
            self.conn,
            self.root,
            self.layout_atoms,
            self.selected_monitor,
        );
        let body_size = self.runtime.committed_size()?;
        here_evidence_with(
            || {
                let layout = query_target_layout(
                    conn,
                    root,
                    atoms,
                    selected,
                    frozen_destination,
                    body_size,
                    explicit,
                )?;
                Ok(layout.and_then(here_destination_identity))
            },
            || self.observe(),
        )
    }

    fn here_correct(
        &mut self,
        target: Point,
        deadline: Instant,
        dispatched: &mut bool,
    ) -> Result<Option<Instant>, HostError> {
        let sent = here_correct_with(
            self.runtime,
            target,
            deadline,
            dispatched,
            |target, deadline, mark| {
                self.window
                    .correct_position(self.conn, target, deadline, mark)
            },
        )?;
        Ok(self.runtime.corrected(target, sent))
    }
}

fn here_destination_identity(
    layout: x11::monitors::destination::DestinationLayout,
) -> Result<control::DestinationIdentity, x11::monitors::destination::DestinationError> {
    // Stage B proves capacity; signed native coordinate limits remain evidence
    // validation, never an outer native acquisition failure.
    checked_probe_bounds(layout.usable_area, layout.body_size).map_err(|error| {
        x11::monitors::destination::DestinationError::Unverifiable(error.to_string())
    })?;
    Ok((&layout).into())
}

fn here_correct_with(
    runtime: &mut ProbeRuntime,
    target: Point,
    deadline: Instant,
    dispatched: &mut bool,
    correct: impl FnOnce(Point, Instant, &mut bool) -> Result<Option<Instant>, HostError>,
) -> Result<Option<Instant>, HostError> {
    if !runtime.visibility_dispatch_eligible() {
        return Err("Bring Here input fence is not settled".into());
    }
    runtime.body = BodyAvailability::Validating;
    correct(target, deadline, dispatched)
}

/// Explicit, already-admitted envelope inputs. The consuming Stage-C primitive
/// alone handles expiry/possible dispatch/checking, with no WM confirmation.
#[allow(clippy::too_many_arguments)]
fn request_here_desktop(
    conn: &impl Connection,
    runtime: &ProbeRuntime,
    root: u32,
    body: u32,
    desktop_atom: u32,
    frozen_destination: u32,
    deadline: Instant,
    dispatched: &mut bool,
) -> Result<bool, HostError> {
    request_here_desktop_with(
        runtime,
        root,
        body,
        desktop_atom,
        frozen_destination,
        deadline,
        dispatched,
        |root, body, atom, target, deadline, dispatched| {
            x11::desktop::DesktopRequest::new(root, body, atom, target)?
                .send_before(conn, deadline, dispatched)
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn request_here_desktop_with(
    runtime: &ProbeRuntime,
    root: u32,
    body: u32,
    desktop_atom: u32,
    frozen_destination: u32,
    deadline: Instant,
    dispatched: &mut bool,
    send: impl FnOnce(u32, u32, u32, u32, Instant, &mut bool) -> Result<bool, HostError>,
) -> Result<bool, HostError> {
    if !runtime.visibility_dispatch_eligible() {
        return Err("Bring Here input fence is not settled".into());
    }
    if frozen_destination == u32::MAX {
        return Err("All-desktops is not an ordinary relocation destination".into());
    }
    send(
        root,
        body,
        desktop_atom,
        frozen_destination,
        deadline,
        dispatched,
    )
}

#[cfg(test)]
#[path = "probe_tests/here_adapter_tests.rs"]
mod here_adapter_tests;

impl<C: Connection> VisibilityHost for NativeVisibility<'_, C> {
    fn restoration_allowed(&mut self) -> Result<bool, HostError> {
        if self.recover_owner.is_some() && !self.recover_owned()? {
            return Err(Box::new(x11::control::OwnershipLost(
                "Lost selection during safety restoration",
            )));
        }
        if self.runtime.display.blocked() {
            return Ok(false);
        }
        if !self.observe_admission()? {
            return Ok(false);
        }
        if self.runtime.display.layout {
            match self.wake_layout() {
                Err(e) if availability::transient(&e) => return Ok(false),
                Err(e) => return Err(e),
                Ok(_) => {}
            }
        }
        Ok(true)
    }
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn layer_atoms(&self) -> LayerAtoms {
        LayerAtoms {
            supported: self.atoms.supported,
            state: self.atoms.state,
            above: self.atoms.above,
            below: self.atoms.below,
        }
    }
    fn observe(&mut self) -> Result<x11::visibility::VisibilitySnapshot, HostError> {
        let snapshot = self
            .atoms
            .observe(self.conn, self.root, self.window.window)?;
        if self.runtime.direct.is_some() {
            match snapshot.candidate.visibility {
                control::Visibility::Minimized | control::Visibility::NotMinimizedElsewhere => {
                    self.runtime.display.visibility(true)
                }
                control::Visibility::NotMinimizedHere => self.runtime.display.visibility(false),
                _ => {}
            }
        }
        if snapshot.evidence.destroyed {
            self.window.window_resource.externally_destroyed();
            self.runtime.unavailable(true);
        }
        Ok(snapshot)
    }
    fn noop_ready(&self) -> bool {
        self.runtime.body_input_ready() && self.runtime.correction.is_none()
    }
    fn placement_busy(&self) -> bool {
        self.runtime.correction.is_some()
    }
    fn fenced(&self) -> bool {
        self.runtime.input_fence.blocked
    }
    fn fence_settled(&self) -> bool {
        self.runtime.visibility_dispatch_eligible()
    }
    fn deferred_placement(&mut self, placement: &ShowPlacement) -> Result<bool, HostError> {
        if self.runtime.correction.is_some() {
            return Ok(false);
        }
        self.runtime.body = BodyAvailability::Validating;
        self.runtime.placement_with(
            self.window,
            placement.input.geometry,
            &placement.input.bounds,
            |window, target| window.configure_position(self.conn, target),
        )?;
        Ok(self.runtime.body == BodyAvailability::Ready)
    }
    fn fence(&mut self) -> Result<(), HostError> {
        self.runtime.fence_visibility_input(self.conn, self.window)
    }
    fn iconify(&mut self, deadline: Instant, dispatched: &mut bool) -> Result<bool, HostError> {
        if !self.runtime.visibility_dispatch_eligible() {
            return Err("Hide input fence is not settled".into());
        }
        self.atoms.request_iconify_before(
            self.conn,
            self.root,
            self.window.window,
            deadline,
            dispatched,
        )
    }
    fn restore(&mut self, deadline: Instant, dispatched: &mut bool) -> Result<bool, HostError> {
        if !self.runtime.visibility_dispatch_eligible() {
            return Err("Show input fence is not settled".into());
        }
        self.atoms
            .request_restore_before(self.conn, self.window.window, deadline, dispatched)
    }
    fn hidden(
        &mut self,
        hidden: bool,
        deadline: Instant,
        dispatched: &mut bool,
    ) -> Result<bool, HostError> {
        if !self.runtime.visibility_dispatch_eligible() {
            return Err("Off-workspace visibility input fence is not settled".into());
        }
        self.atoms.request_hidden_before(
            self.conn,
            self.root,
            self.window.window,
            hidden,
            deadline,
            dispatched,
        )
    }
    fn placement(&mut self) -> Result<ShowPlacement, HostError> {
        let layout = x11::monitors::query_control_layout(
            self.conn,
            self.root,
            self.layout_atoms,
            self.selected_monitor,
        )?;
        let body_size = self.runtime.committed_size()?;
        let bounds = layout.policy.resting(body_size)?;
        let geometry = self
            .runtime
            .look_at_window(self.window, self.conn, self.root)?;
        if self.runtime.direct.is_some() {
            self.runtime.carry.layout(&layout);
            self.runtime.display.observe_workarea(&layout);
        }
        self.runtime.observe_routine_bounds(*self.bounds, bounds);
        *self.bounds = bounds;
        *self.area = layout.usable_area();
        Ok(ShowPlacement {
            body_size,
            area: layout.usable_area(),
            current_desktop: layout.current_desktop,
            input: InputPlacement {
                selected_monitor: self.selected_monitor,
                observed_monitor: layout
                    .primary_monitor
                    .as_ref()
                    .ok_or("Retained monitor unavailable")?
                    .name_atom,
                geometry,
                bounds,
            },
        })
    }
    fn correct(
        &mut self,
        target: Point,
        deadline: Instant,
        dispatched: &mut bool,
    ) -> Result<Option<Instant>, HostError> {
        self.runtime.body = BodyAvailability::Validating;
        let sent = self
            .window
            .correct_show_position(self.conn, target, deadline, dispatched)?;
        Ok(self.runtime.corrected(target, sent))
    }
    fn enable(
        &mut self,
        snapshot: &x11::visibility::VisibilitySnapshot,
        placement: &InputPlacement,
        deadline: Option<Instant>,
    ) -> Result<bool, HostError> {
        if deadline.is_some_and(|dl| Instant::now() >= dl)
            || (self.runtime.direct.is_some() && self.runtime.body_region().is_none())
        {
            return Ok(false);
        }
        self.runtime.display.visibility(false);
        if self.runtime.display.first_step {
            if let Some(input) = &mut self.runtime.developer_input {
                input.reject_buffered();
            }
        }
        self.window.confirmed_origin = placement.geometry.origin();
        self.runtime.settle_window(self.window);
        self.runtime.body = BodyAvailability::Ready;
        self.runtime
            .restore_visibility_input(self.conn, self.window, snapshot, placement)?;
        self.observe_admission()
    }
    fn recover_owned(&mut self) -> Result<bool, HostError> {
        use x11rb::protocol::xproto::ConnectionExt;
        let (selection, control_xid) = self
            .recover_owner
            .ok_or("Recover Top requires its admitted owner identity")?;
        Ok(self.conn.get_selection_owner(selection)?.reply()?.owner == control_xid)
    }
    fn recover_evidence(&mut self, destination: u32) -> Result<HereEvidence, HostError> {
        self.here_observe(destination, false)
    }
    fn recover_geometry(
        &mut self,
        layout: control::DestinationIdentity,
    ) -> Result<geometry::Rect, HostError> {
        // Match ordinary placement's borrowed resource updates, using only the
        // already admitted strict identity rather than a new legacy layout.
        if layout.body_size != self.runtime.committed_size()? {
            return Err("Recover placement lost its committed body extent".into());
        }
        self.runtime
            .observe_routine_bounds(*self.bounds, layout.valid_origins);
        *self.bounds = layout.valid_origins;
        *self.area = layout.usable_area;
        self.runtime
            .look_at_window(self.window, self.conn, self.root)
    }
    fn recover_input_ready(&self) -> bool {
        here_runtime_ready(self.runtime, self.window)
    }
    fn restrict_recover_correction(&mut self) {
        self.runtime.input_fence.automatic_correction_blocked = true;
    }
    fn restore_recover(
        &mut self,
        operation: &mut control::ActiveOperation,
        deadline: Instant,
        dispatched: &mut bool,
    ) -> Result<bool, HostError> {
        if !self.runtime.visibility_dispatch_eligible() {
            return Err("Recover restoration requires a settled input fence".into());
        }
        let (atoms, conn, body) = (self.atoms, self.conn, self.window.window);
        atoms.request_restore_guarded_before(conn, body, deadline, dispatched, || {
            Ok(recover_visibility_guard(operation, self)?
                && operation.detail.visibility == control::Visibility::Minimized)
        })
    }
}

fn recover_layer_dispatch_eligible(
    operation: &mut control::ActiveOperation,
    host: &mut impl VisibilityHost,
) -> Result<bool, HostError> {
    if recover_readiness(operation, host, true)?.is_none() || !host.recover_input_ready() {
        let reason = operation
            .placement
            .invalidation_reason()
            .unwrap_or(control::Reason::Unverifiable);
        reject_recover(operation, reason);
        return Ok(false);
    }
    if !operation.recover_layer_mutation_eligible(host.now()) {
        reject_recover(operation, control::Reason::ConfirmationTimeout);
        return Ok(false);
    }
    Ok(true)
}

impl<C: Connection> NativeVisibility<'_, C> {
    fn read_only_layer(
        &mut self,
        op: &mut control::ActiveOperation,
    ) -> Result<Result<ObservedLayer, RemoteLayerIssue>, HostError> {
        use x11::monitors::destination::CallerDesktop;
        if !self.observe_admission()? {
            return Ok(Err(RemoteLayerIssue::Unverifiable));
        }
        let before = CallerDesktop::owner_read(self.conn, self.root, self.layout_atoms)?;
        let snapshot = self.observe()?;
        let after = CallerDesktop::owner_read(self.conn, self.root, self.layout_atoms)?;
        if !self.recover_owned()? {
            return Err(Box::new(x11::control::OwnershipLost(
                "Lost selection during layer request",
            )));
        }
        let Ok(context) = before else {
            return Ok(Err(RemoteLayerIssue::Unverifiable));
        };
        if after != Ok(context)
            || !here_observation(&snapshot)
                .membership
                .is_some_and(|(_, c)| c == context.frozen_destination())
        {
            return Ok(Err(RemoteLayerIssue::WorkspaceChanged));
        }
        Ok(qualify_only_read(
            op,
            self.layer_atoms(),
            &snapshot,
            context.count(),
        ))
    }
}

impl<C: Connection> BringTopHost for NativeVisibility<'_, C> {
    fn qualify_layer(
        &self,
        snapshot: &x11::visibility::VisibilitySnapshot,
        baseline: control::VisibilityBaseline,
    ) -> Result<ObservedLayer, RemoteLayerIssue> {
        self.layer_atoms().qualify_remote(snapshot, baseline)
    }
    fn service_above(
        &mut self,
        operation: &mut control::ActiveOperation,
    ) -> Result<(LayerOutcome, Option<RemoteLayerIssue>), HostError> {
        let atoms = self.layer_atoms();
        let baseline = operation.show.baseline;
        let mut layers = std::mem::take(&mut self.runtime.layers);
        let host = std::cell::RefCell::new(&mut *self);
        let result = service_remote_layer_with(
            &mut layers,
            operation,
            |operation| {
                let mut h = host.borrow_mut();
                if operation.command.layer().is_some() {
                    return h.read_only_layer(operation);
                }
                let baseline = baseline.expect("visibility readiness establishes baseline");
                if recover_top(operation) {
                    let (evidence, decision) = read_recover_top(operation, &mut **h)?;
                    return Ok(match decision {
                        control::HereDecision::Destination => {
                            atoms.qualify_remote(&evidence.snapshot, baseline)
                        }
                        control::HereDecision::Pending => Err(RemoteLayerIssue::Waiting),
                        _ => Err(RemoteLayerIssue::WorkspaceChanged),
                    });
                }
                atoms.read_remote(h.atoms, h.conn, h.root, h.window.window, baseline)
            },
            || {
                let h = host.borrow();
                atoms.read_support(h.conn, h.root)
            },
            |mutation, operation, dispatched| {
                let mut h = host.borrow_mut();
                if recover_top(operation) && !recover_layer_dispatch_eligible(operation, &mut **h)?
                {
                    return Ok(false);
                }
                if operation.command.layer().is_some() {
                    let prior = operation.detail.layer;
                    if h.read_only_layer(operation)?.is_err()
                        || prior != operation.detail.layer
                        || Instant::now() >= operation.deadline
                    {
                        return Ok(false);
                    }
                }
                atoms.send_marked(h.conn, h.root, h.window.window, mutation, dispatched)?;
                Ok(true)
            },
            Instant::now,
        );
        self.runtime.layers = layers;
        result
    }
    fn abort_above(&mut self) {
        abort_layer(&mut self.runtime.layers, "remote operation ended");
    }
    fn layer_deadline(&self) -> Option<Instant> {
        self.runtime.layers.deadline()
    }
}

fn visibility_event(
    event: &Event,
    root: u32,
    body: u32,
    visibility: &x11::visibility::VisibilityAtoms,
    layout: &x11::monitors::LayoutAtoms,
) -> bool {
    relevant_layout_event(event, root, body, layout)
        || matches!(event, Event::MapNotify(e) if e.window == body)
        || matches!(event, Event::UnmapNotify(e) if e.window == body)
        || matches!(event, Event::DestroyNotify(e) if e.window == body)
        || matches!(event, Event::ConfigureNotify(e) if e.window == body)
        || matches!(event, Event::PropertyNotify(e) if
            (e.window == body && [visibility.state, visibility.wm_state, visibility.desktop].contains(&e.atom))
            || (e.window == root && [visibility.current_desktop, visibility.supported].contains(&e.atom)))
}

fn visibility_layout_interruption(
    event: &Event,
    root: u32,
    layout: &x11::monitors::LayoutAtoms,
) -> bool {
    matches!(
        event,
        Event::RandrNotify(_) | Event::RandrScreenChangeNotify(_)
    ) || matches!(event, Event::ConfigureNotify(e) if e.window == root)
        || matches!(event, Event::PropertyNotify(e) if e.window == root && e.atom == layout.workarea)
}

fn here_evidence_event(
    event: &Event,
    root: u32,
    body: u32,
    visibility: &x11::visibility::VisibilityAtoms,
    layout: &x11::monitors::LayoutAtoms,
) -> bool {
    visibility_event(event, root, body, visibility, layout)
        || matches!(event, Event::PropertyNotify(e) if e.window == root
            && [layout.number_of_desktops, layout.desktop_viewport].contains(&e.atom))
}

fn remote_owns_placement(operation: &control::ActiveOperation) -> bool {
    matches!(
        operation.command,
        control::Command::BringHere | control::Command::Send
    ) || (operation.command == control::Command::Recover && !remote_owns_layer(operation))
}

/// Consume before every legacy map/layout/geometry consumer. Notification
/// payloads never establish proof, including expected relocation UnmapNotify.
fn route_here_evidence_event(
    operation: Option<&mut control::ActiveOperation>,
    event: &Event,
    root: u32,
    body: u32,
    visibility: &x11::visibility::VisibilityAtoms,
    layout: &x11::monitors::LayoutAtoms,
) -> bool {
    if let Some(operation) = operation.filter(|op| remote_owns_placement(op) || recover_top(op)) {
        if here_evidence_event(event, root, body, visibility, layout) {
            mark_remote_observation(operation, false);
            return remote_consumes_visibility_event(operation, event, body);
        }
    }
    false
}

fn remote_deadline(owner: &ControlWindow) -> Option<Instant> {
    owner.active().map(remote_operation_deadline)
}

fn remote_operation_deadline(operation: &control::ActiveOperation) -> Instant {
    if remote_owns_placement(operation) && !recover_top(operation) {
        let cutoff = here_cutoff(operation);
        return operation
            .placement
            .correction()
            .map_or(cutoff, |(_, dl)| dl.min(cutoff));
    }
    if remote_owns_layer(operation) {
        return operation
            .bring_top
            .layer_admitted
            .map_or(operation.deadline, |admitted| {
                (admitted + layer::CONFIRMATION_TIMEOUT).min(operation.deadline)
            });
    }
    let cutoff = visibility_cutoff(operation);
    if operation.command == control::Command::Hide {
        return cutoff;
    }
    operation
        .show
        .correction
        .map_or(cutoff, |(_, dl)| dl.min(cutoff))
}

fn remote_owns_layer(operation: &control::ActiveOperation) -> bool {
    (operation.command.layer().is_some()
        || operation.command == control::Command::BringTop
        || recover_top(operation))
        && operation.stage == control::Stage::Layer
}

/// G Layer owns evidence notifications, while body ConfigureNotify remains on
/// the ordinary movement reconciliation path.
fn remote_consumes_visibility_event(
    operation: &control::ActiveOperation,
    event: &Event,
    body: u32,
) -> bool {
    !remote_owns_layer(operation) || !matches!(event, Event::ConfigureNotify(e) if e.window == body)
}

fn local_layer_service_allowed(operation: Option<&control::ActiveOperation>) -> bool {
    !operation.is_some_and(|op| remote_owns_layer(op) || remote_owns_placement(op))
}

fn remote_service_due(operation: &control::ActiveOperation, now: Instant) -> bool {
    let observe = match operation.command {
        control::Command::Show => operation.show.observe,
        control::Command::Hide => operation.hide.observe,
        control::Command::BringTop if remote_owns_layer(operation) => {
            operation.bring_top.layer_observe
        }
        control::Command::BringTop => operation.show.observe,
        control::Command::LayerAbove
        | control::Command::LayerNormal
        | control::Command::LayerBelow => operation.bring_top.layer_observe,
        control::Command::Send | control::Command::BringHere => {
            operation.placement.observation_due()
        }
        control::Command::Recover if !recover_top(operation) => {
            operation.placement.observation_due()
        }
        control::Command::Recover if remote_owns_layer(operation) => {
            operation.bring_top.layer_observe
        }
        control::Command::Recover => operation.show.observe,
    };
    observe || now >= remote_operation_deadline(operation)
}

fn mark_remote_observation(operation: &mut control::ActiveOperation, layout_interrupted: bool) {
    match operation.command {
        control::Command::Show | control::Command::BringTop => {
            operation.show.observe = true;
            operation.show.layout_interrupted |= layout_interrupted;
            if remote_owns_layer(operation) {
                operation.bring_top.layer_observe = true;
            }
        }
        control::Command::Hide => {
            operation.hide.observe = true;
            operation.hide.layout_interrupted |= layout_interrupted;
        }
        control::Command::LayerAbove
        | control::Command::LayerNormal
        | control::Command::LayerBelow => operation.bring_top.layer_observe = true,
        control::Command::Send | control::Command::BringHere => {
            operation.placement.request_here_observation()
        }
        control::Command::Recover => {
            // Notifications invalidate readiness, never the immutable identity,
            // history, correction allowance or phase deadlines. Fresh strict
            // reads distinguish equal layout evidence from confirmed drift.
            operation.placement.request_here_observation();
            let dispatched = operation.detail.progress.host_mutation_dispatched;
            operation.detail = control::preflight_detail(control::Reason::None, operation.stage);
            operation.detail.progress.host_mutation_dispatched = dispatched;
            operation.detail.placement = operation.placement.proof;
            if recover_top(operation) {
                operation.show.observe = true;
                if remote_owns_layer(operation) {
                    operation.bring_top.layer_observe = true;
                }
            }
        }
    }
}

/// Both routing sites preserve event order and give consumed requests a visibility
/// progression boundary before the next event or socket wait.
fn route_owner_request_with<O, H>(
    owner: &mut O,
    host: &mut H,
    route: impl FnOnce(&mut O, &mut H) -> Result<bool, HostError>,
    service: impl FnOnce(&mut O, &mut H) -> Result<(), HostError>,
) -> Result<bool, HostError> {
    let consumed = route(owner, host)?;
    if consumed {
        service(owner, host)?;
    }
    Ok(consumed)
}

fn route_owner_request<C: Connection>(
    owner: &mut ControlWindow,
    event: &Event,
    host: &mut NativeVisibility<'_, C>,
) -> Result<bool, HostError> {
    route_owner_request_with(
        owner,
        host,
        |owner, host| {
            let mut busy =
                host.runtime.startup.is_some() || host.runtime.layers.pending().is_some();
            if let Event::ClientMessage(message) = event {
                if host.runtime.direct.is_some()
                    && owner.is_request(message)
                    && control::Command::try_from(message.data.as_data32()[0] & 0xffff)
                        != Ok(control::Command::Hide)
                {
                    busy |= !host.observe_admission()?;
                    if !busy && host.runtime.display.layout {
                        match host.wake_layout() {
                            Err(e) if availability::transient(&e) => busy = true,
                            Err(e) => return Err(e),
                            Ok(_) => {}
                        }
                    }
                }
            }
            owner.route_request(
                host.conn,
                event,
                host.runtime.menu.as_ref().map(|popup| popup.window),
                busy,
            )
        },
        |owner, host| {
            if let Some(op) = owner.active() {
                if user_placement(op) {
                    if let Some(routine) = &mut host.runtime.brain.routine {
                        routine.placement(None);
                    }
                }
                // Admission and terminal completion can both happen in this
                // call, so the next event boundary alone cannot see the pause.
                host.runtime.interrupt_frame_eligibility(Instant::now())?;
                // Keep native tracking for the control's existing placement
                // admission and fence, but retire the trajectory's clock.
                host.runtime.ground_evaluation_needed();
                host.runtime.end_flight(host.window, "owner operation")?;
                host.runtime.interrupt_intent("owner operation")?;
            }
            service_owner_operation(owner, host)
        },
    )
}

/// A failed enabling check may still have changed native SHAPE. Re-fence once
/// for safety and settle possible automatic capture; never retry enabling/map.
fn service_show_safely_with(
    operation: &mut control::ActiveOperation,
    host: &mut impl VisibilityHost,
) -> Result<Option<control::OperationResult>, HostError> {
    let outcome = service_show_with(operation, host);
    let failed = match &outcome {
        Err(_) => true,
        Ok(Some(result)) => result.status() != control::Status::Success,
        Ok(None) => false,
    };
    if failed
        && matches!(
            operation.show.phase,
            control::ShowPhase::EnablingInput | control::ShowPhase::InputRestored
        )
    {
        let cleanup = host.fence();
        if let Err(error) = &cleanup {
            failed!(Err, "[SHOW] Input safety cleanup", error);
        }
        match (outcome, cleanup) {
            (Err(original), _) => Err(original),
            (Ok(_), Err(cleanup)) => Err(cleanup),
            (Ok(outcome), Ok(())) => Ok(outcome),
        }
    } else {
        outcome
    }
}

fn interrupted_control(
    op: &mut control::ActiveOperation,
    now: Instant,
) -> control::OperationResult {
    use control::{Command, Reason};
    let reason = if now >= remote_operation_deadline(op) {
        Reason::ConfirmationTimeout
    } else {
        Reason::Unverifiable
    };
    match op.command {
        Command::LayerAbove | Command::LayerNormal | Command::LayerBelow => {
            op.layer_failure(reason, control::Stage::Layer)
        }
        Command::Send | Command::BringHere => {
            let end = incomplete_here(op, reason);
            standalone_here_result(op, end)
        }
        Command::Recover => incomplete_recover(op, reason),
        Command::BringTop => {
            compose_bring_top_result(op, reason, control::Confirmation::default(), false, false)
        }
        Command::Show => show_result(op, control::Status::Failed, reason, None),
        Command::Hide => unreachable!("Hide remains admitted"),
    }
}

fn user_placement(op: &control::ActiveOperation) -> bool {
    matches!(op.origin, control::Origin::Ipc(_) | control::Origin::Popup)
        && matches!(
            op.command,
            control::Command::Send | control::Command::BringHere | control::Command::Recover
        )
}

impl ProbeRuntime {
    fn local_operation(
        &mut self,
        owner: &mut ControlWindow,
        origin: control::Origin,
        command: control::Command,
    ) -> Result<(), HostError> {
        if self.startup.is_some()
            || self.layers.pending().is_some()
            || owner.active().is_some()
            || owner.is_starting()
            || self.display.busy(command)
        {
            same!(Err, "[CONTROL] {origin:?} {command} Busy");
            return Ok(());
        }
        self.interrupt_frame_eligibility(Instant::now())?;
        self.ground_evaluation_needed();
        let mut op = control::ActiveOperation::begin(
            origin,
            command,
            control::NO_DESTINATION,
            Instant::now(),
        );
        op.start();
        if !owner.internal(op) {
            same!(Err, "[CONTROL] {origin:?} {command} Busy")
        }
        Ok(())
    }
    fn daily_menu(
        &mut self,
        owner: &mut ControlWindow,
        window: &mut ManagedProbeWindow,
        outcome: MenuOutcome,
    ) -> Result<bool, HostError> {
        use control::{Command, Origin};
        use interaction::MenuItem::*;
        match outcome {
            MenuOutcome::SetLayer(layer) if self.body == BodyAvailability::Ready => self
                .local_operation(
                    owner,
                    Origin::Popup,
                    match layer {
                        Layer::Normal => Command::LayerNormal,
                        Layer::Above => Command::LayerAbove,
                        Layer::Below => Command::LayerBelow,
                    },
                )?,
            MenuOutcome::Semantic(Hide) => {
                self.local_operation(owner, Origin::Popup, Command::Hide)?
            }
            MenuOutcome::Semantic(Character) => {
                if owner.active().is_some()
                    || self.layers.pending().is_some()
                    || self.startup.is_some()
                {
                    same!(Err, "[CONTROL] Character Busy")
                } else if let Some(p) = &mut self.preferences {
                    p.character();
                    self.save_preferences()?;
                }
            }
            MenuOutcome::Semantic(item @ (Pause | Resume)) => {
                self.pause_movement(window, item == Pause)?
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    // Completion is an owner decision even if the caller vanished.
    fn record_completion(
        &mut self,
        op: &control::ActiveOperation,
        status: control::Status,
    ) -> Result<(), HostError> {
        if user_placement(op) {
            if let Some(routine) = &mut self.brain.routine {
                routine.placement(
                    (status == control::Status::Success)
                        .then_some(op.placement.destination_desktop),
                );
            }
        }
        if status == control::Status::Success {
            if let Some(p) = &mut self.preferences {
                p.confirmed(
                    op.origin,
                    op.command,
                    op.placement.destination_desktop,
                    status,
                );
                self.save_preferences()?;
            }
        }
        Ok(())
    }

    /// The one end of an operation of the owner, whatever its result: its
    /// correction is settled before anything is recorded or restored.
    fn finish_owner_operation(
        &mut self,
        window: &mut ManagedProbeWindow,
        op: &control::ActiveOperation,
        status: control::Status,
    ) -> Result<(), HostError> {
        self.end_owner_correction(window);
        self.record_completion(op, status)
    }

    fn save_preferences(&mut self) -> Result<(), HostError> {
        if self
            .preferences
            .as_ref()
            .is_some_and(settings::Preferences::needs_save)
        {
            self.save_with(Instant::now(), |r| r.preferences.as_mut().unwrap().save())?;
        }
        Ok(())
    }
    fn save_with(&mut self, now: Instant, save: impl FnOnce(&mut Self)) -> Result<(), HostError> {
        self.interrupt_frame_eligibility(now)?;
        save(self);
        Ok(())
    }
}

impl<C: Connection> NativeVisibility<'_, C> {
    fn advance_startup(&mut self, owner: &mut ControlWindow) -> Result<(), HostError> {
        let Some(mut reservation) = self.runtime.startup.take() else {
            return Ok(());
        };
        if self.runtime.display.reconciling()
            || !self.observe_admission()?
            || !self.runtime.body_input_ready()
            || self.placement_busy()
            || !self.runtime.input_obligations_settled()
            || Instant::now() >= reservation.deadline
        {
            loud!(Err, "[SETTINGS] Startup reservation expired or unavailable");
            return Ok(());
        }
        let mut context = None;
        if reservation.layer.is_none() && reservation.workspace.is_some() {
            let current = x11::monitors::destination::CallerDesktop::owner_read(
                self.conn,
                self.root,
                self.layout_atoms,
            )?;
            let snapshot = self.observe()?;
            if snapshot.candidate.visibility != control::Visibility::NotMinimizedHere {
                return Ok(());
            }
            context = current
                .ok()
                .filter(|c| {
                    here_observation(&snapshot).membership
                        == Some((c.frozen_destination(), c.frozen_destination()))
                })
                .map(|c| (c.frozen_destination(), c.count()));
        }
        if let Some(op) = reservation.take_step(Instant::now(), context) {
            self.runtime.interrupt_frame_eligibility(Instant::now())?;
            if owner.internal(op) {
                self.runtime.startup = Some(reservation);
            }
        }
        Ok(())
    }

    fn terminal_restore(&mut self, owner: &mut ControlWindow) -> Result<(), HostError> {
        if self.runtime.body == BodyAvailability::Destroyed {
            return Ok(());
        }
        owner.verify_startup_ownership(self.conn)?;
        self.recover_owner = Some(owner.identity());
        let restored = restore_deferred_input(self);
        terminal_layout_result(self.runtime, restored)
    }

    fn snapshot_position(
        &mut self,
        owner: &mut ControlWindow,
        drag: Option<Point>,
    ) -> Result<(), HostError> {
        if self
            .runtime
            .preferences
            .as_ref()
            .is_none_or(|p| !p.writable)
            || owner.is_starting()
            || self.runtime.startup.is_some()
            || !here_runtime_ready(self.runtime, self.window)
            || self.runtime.display.reconciling()
        {
            return Ok(());
        }
        owner.verify_startup_ownership(self.conn)?;
        let current = x11::monitors::destination::CallerDesktop::owner_read(
            self.conn,
            self.root,
            self.layout_atoms,
        )?;
        let Ok(context) = current else { return Ok(()) };
        let desktop = context.frozen_destination();
        let evidence = self.here_observe(desktop, false)?;
        let Ok(layout) = evidence.layout else {
            return Ok(());
        };
        let actual = self
            .runtime
            .look_at_window(self.window, self.conn, self.root)?;
        if actual.origin() != self.window.confirmed_origin()
            || drag.is_some_and(|d| d != actual.origin())
            || actual.size() != layout.body_size
            || !layout.valid_origins.contains(actual.origin())
        {
            return Ok(());
        }
        let local = match x11::monitors::query_control_layout(
            self.conn,
            self.root,
            self.layout_atoms,
            self.selected_monitor,
        ) {
            Ok(l) => l,
            Err(e) if availability::transient(&e) => return Ok(()),
            Err(e) => return Err(e),
        };
        let fresh = self.here_observe(desktop, false)?;
        if fresh.layout != Ok(layout)
            || layout.desktop_count != context.count()
            || local.current_desktop != desktop
            || local.usable_area() != layout.usable_area
            || fresh.observation != evidence.observation
            || fresh.observation.visibility != control::Visibility::NotMinimizedHere
            || fresh.observation.membership != Some((desktop, desktop))
            || !self.observe_admission()?
        {
            return Ok(());
        }
        owner.verify_startup_ownership(self.conn)?;
        let position =
            settings::Position::new(&local, context.count(), actual.origin(), actual.width);
        self.runtime
            .preferences
            .as_mut()
            .unwrap()
            .position(position);
        self.runtime.save_preferences()
    }
}

fn terminal_layout_result(
    runtime: &mut ProbeRuntime,
    result: Result<(), HostError>,
) -> Result<(), HostError> {
    match result {
        Err(e) if runtime.direct.is_some() && availability::transient(&e) => {
            runtime.display.layout = true;
            failed!(Err, "[CONTROL] Deferring local restoration", &e);
            Ok(())
        }
        other => other,
    }
}

fn service_owner_operation<C: Connection>(
    owner: &mut ControlWindow,
    host: &mut NativeVisibility<'_, C>,
) -> Result<(), HostError> {
    // A completed first step may leave the second ready immediately.
    // Bound same-turn progression to the two reserved operations.
    for _ in 0..2 {
        if owner.active().is_none() {
            host.advance_startup(owner)?;
        }
        let Some(op) = owner.active().copied() else {
            return Ok(());
        };
        let mut terminal = None;
        let outcome = progress_owner_operation(owner, host, &mut terminal);
        let Some(result) = terminal else {
            return outcome;
        };
        let status = result.status();
        let saved = host
            .runtime
            .finish_owner_operation(host.window, &op, status);
        // An earlier native error always wins, including over a timing fault.
        outcome.and(saved)?;
        if (op.command == control::Command::Send
            && matches!(status, control::Status::Failed | control::Status::Partial))
            || (op.command.layer().is_some() && host.fenced())
        {
            host.terminal_restore(owner)?;
        }
        if op.origin != control::Origin::Startup {
            return Ok(());
        }
        if op.command == control::Command::Send {
            host.runtime.startup = None;
            return Ok(());
        }
    }
    Ok(())
}

fn progress_owner_operation<C: Connection>(
    owner: &mut ControlWindow,
    host: &mut NativeVisibility<'_, C>,
    terminal: &mut Option<control::OperationResult>,
) -> Result<(), HostError> {
    let Some(operation) = owner.active_mut() else {
        return Ok(());
    };
    let interrupted = host.runtime.display.busy(operation.command);
    if !interrupted
        && !remote_service_due(operation, host.now())
        && !host
            .layer_deadline()
            .is_some_and(|dl| remote_owns_layer(operation) && host.now() >= dl)
    {
        return Ok(());
    }
    // Placement borrows the one active slot before the legacy ownership check.
    // Both phases validate ownership through the shared D4.1 failure policy.
    if owner.service_here_with(host.conn, |active, selection, control_xid, reply| {
        let reply = |r| {
            *terminal = Some(r);
            reply(r)
        };
        let mut here = NativeHere {
            visibility: host,
            selection,
            control_xid,
        };
        if interrupted {
            if !here.owned()? {
                return fail_here_owner_with(
                    active,
                    &mut here,
                    reply,
                    Box::new(x11::control::OwnershipLost(
                        "Lost owner during display interruption",
                    )),
                );
            }
            let result = interrupted_control(active.as_mut().unwrap(), here.now());
            let outcome =
                finalize_bring_here_with(active.as_mut().unwrap(), &mut here, Ok(Some(result)));
            return complete_here_owner_with(active, outcome, reply);
        }
        service_admitted_placement_with(active, &mut here, reply)
    })? {
        return Ok(());
    }
    if owner
        .active()
        .is_some_and(|op| op.command.layer().is_some())
    {
        host.recover_owner = Some(owner.identity());
    }
    owner.verify_active_ownership(host.conn)?;
    let operation = owner
        .active_mut()
        .expect("active remote operation checked above");
    if interrupted {
        if remote_owns_layer(operation) {
            host.abort_above();
        }
        let result = interrupted_control(operation, host.now());
        *terminal = Some(result);
        return owner.complete(host.conn, result);
    }
    let outcome = service_remote_with(operation, host);
    match outcome {
        Ok(Some(result)) => {
            *terminal = Some(result);
            owner.complete(host.conn, result)
        }
        Ok(None) => Ok(()),
        Err(error) => {
            let reason = if operation.detail.reason == control::Reason::ReleaseFailed
                && (!host.runtime.input_fence.empty_confirmed || !host.runtime.pointer.is_grabbed())
            {
                control::Reason::X11Failure
            } else {
                operation.detail.reason
            };
            let result = match operation.command {
                control::Command::BringHere
                | control::Command::Recover
                | control::Command::Send => {
                    unreachable!("Placement uses the shared owner finalizer")
                }
                control::Command::LayerAbove
                | control::Command::LayerNormal
                | control::Command::LayerBelow => {
                    host.abort_above();
                    operation.layer_failure(
                        if error.is::<x11::control::OwnershipLost>() {
                            control::Reason::OwnershipLost
                        } else {
                            control::Reason::X11Failure
                        },
                        control::Stage::Layer,
                    )
                }
                control::Command::Hide => hide_result(operation, control::Status::Failed, reason),
                control::Command::Show => {
                    show_result(operation, control::Status::Failed, reason, None)
                }
                control::Command::BringTop => {
                    host.abort_above();
                    match finish_bring_top_with(operation, host, reason, false) {
                        Ok(result) => result,
                        Err(_) => {
                            operation.detail.visibility = control::Visibility::Unknown;
                            operation.detail.layer = control::LayerObservation::Unknown;
                            operation.detail.workspace = control::Workspace::Unknown;
                            compose_bring_top_result(
                                operation,
                                reason,
                                control::Confirmation::default(),
                                false,
                                false,
                            )
                        }
                    }
                }
            };
            if let Err(reply) = owner.complete(host.conn, result) {
                failed!(Err, "[CONTROL] Terminal reply after failure", &reply);
            }
            Err(error) // original owner-local failure has priority
        }
    }
}

/// Finalize still-active placement before global cleanup can classify it as
/// Closing. Legacy commands and cleared slots pass the exact error through.
fn fail_owner_operation<C: Connection>(
    owner: &mut ControlWindow,
    host: &mut NativeVisibility<'_, C>,
    original: HostError,
) -> HostError {
    if let Some(op) = owner.active().filter(|op| op.command.layer().is_some()) {
        let reason = if original.is::<x11::control::OwnershipLost>() {
            control::Reason::OwnershipLost
        } else {
            control::Reason::X11Failure
        };
        let result = op.layer_failure(reason, control::Stage::Shutdown);
        host.abort_above();
        if let Err(e) = owner.complete(host.conn, result) {
            failed!(Err, "[CONTROL] Fatal completion", &e)
        }
        return original;
    }
    let mut original = Some(original);
    match owner.service_here_with(host.conn, |active, selection, control_xid, reply| {
        let mut here = NativeHere {
            visibility: host,
            selection,
            control_xid,
        };
        fail_here_owner_with(
            active,
            &mut here,
            reply,
            original.take().expect("one Here fatal dispatch"),
        )
    }) {
        Err(original) => original,
        Ok(false) => original.expect("non-Here fatal error was not consumed"),
        Ok(true) => unreachable!("fatal Here finalization returns the original error"),
    }
}

/// Independent of any completed visibility command: later local lifecycle evidence validates
/// placement before restoring fenced input. No remote result is resurrected.
fn restore_deferred_input(host: &mut impl VisibilityHost) -> Result<(), HostError> {
    if !host.fence_settled() || !host.restoration_allowed()? {
        return Ok(());
    }
    let snapshot = host.observe()?;
    if snapshot.candidate.visibility != control::Visibility::NotMinimizedHere {
        return Ok(());
    }
    let placement = host.placement()?;
    if snapshot
        .observation
        .as_ref()
        .is_none_or(|o| o.current_desktop != control::Evidence::Readable(placement.current_desktop))
    {
        return Ok(());
    }
    if !host.deferred_placement(&placement)? {
        return Ok(());
    }
    let fresh = host.observe()?;
    let verified = host.placement()?;
    if fresh.candidate.visibility == control::Visibility::NotMinimizedHere
        && fresh.observation == snapshot.observation
        && verified.area == placement.area
        && verified.current_desktop == placement.current_desktop
        && verified.input.geometry == placement.input.geometry
    {
        if !host.restoration_allowed()? {
            return Ok(());
        }
        if let Err(original) = host.enable(&fresh, &verified.input, None) {
            // A failed SHAPE check may have enabled native input. Re-fence and
            // release potential automatic capture, preserving the primary error.
            if let Err(cleanup) = host.fence() {
                failed!(Err, "[INPUT] Deferred restoration safety cleanup", &cleanup);
            }
            return Err(original);
        }
    }
    Ok(())
}

fn local_layer_after_menu_with(
    remote_busy: bool,
    target: Layer,
    dispatch: impl FnOnce() -> Result<(), HostError>,
) -> Result<(), HostError> {
    if remote_busy {
        same!(
            Err,
            "[LAYER] Request {target:?} rejected: remote operation is Busy"
        );
        Ok(())
    } else {
        dispatch()
    }
}

fn wm_delete_event(
    event: &x11rb::protocol::xproto::ClientMessageEvent,
    window: &ManagedProbeWindow,
) -> bool {
    event.window == window.window
        && event.type_ == window.wm_protocols
        && event.format == 32
        && event.data.as_data32()[0] == window.wm_delete_window
}

#[cfg(feature = "managed-supervisor-fixture")]
fn observation_target(
    runtime: &ProbeRuntime,
    window: &ManagedProbeWindow,
    pixmap: u32,
    owner_busy: bool,
) -> Option<managed_vulkan_evidence::Target> {
    let frame = runtime.frames.committed()?;
    let enabled_after = runtime.input_fence.enabled_after?;
    if !runtime.frame_eligible(window, owner_busy)
        || runtime.input_fence.empty_confirmed
        || runtime.pending_map_input.is_some()
        || window.requested_origin != window.confirmed_origin
        || frame.metadata.extent().size() != Size::new(160, 160)
    {
        return None;
    }
    Some(managed_vulkan_evidence::Target {
        identity: frame.identity,
        body: window.window,
        pixmap,
        origin: window.confirmed_origin,
        enabled_after,
        input_blocked: runtime.input_fence.blocked,
        temporary_empty_confirmed: runtime.input_fence.empty_confirmed,
        interaction_suppressed: matches!(
            runtime.interaction.state(),
            InteractionState::SuppressedUntilRelease { .. }
        ),
    })
}

#[cfg(feature = "managed-supervisor-fixture")]
#[allow(clippy::too_many_arguments)]
fn observe_managed_commitment(
    conn: &impl Connection,
    runtime: &mut ProbeRuntime,
    window: &ManagedProbeWindow,
    renderer: &Renderer,
    owner: &ControlWindow,
    root: u32,
    alpha: x11::visual::AlphaVisualInfo,
    buffered: &mut Option<(Event, u64)>,
) {
    use managed_vulkan_evidence::{Layout, LiveBody, NativeReplies};
    use x11rb::protocol::{
        shape::SK,
        xproto::{ConnectionExt as _, ImageFormat},
    };

    let Some(mut capture) = runtime
        .managed
        .as_mut()
        .and_then(|managed| managed.evidence.take())
    else {
        return;
    };
    let managed = runtime.managed.as_ref().expect("managed owner");
    let target = || observation_target(runtime, window, renderer.pixmap, owner.active().is_some());
    let at = || {
        managed
            .evidence_time(Instant::now())
            .ok_or("native observation time unavailable")
    };
    let live = |target: managed_vulkan_evidence::Target| -> Result<LiveBody, HostError> {
        let attrs = conn.get_window_attributes(target.body)?.reply()?;
        let geometry = conn.get_geometry(target.body)?.reply()?;
        let placement = conn
            .translate_coordinates(target.body, root, 0, 0)?
            .reply()?;
        if geometry.root != root {
            return Err("body root changed".into());
        }
        let live = LiveBody {
            map_state: attrs.map_state.into(),
            visual: attrs.visual,
            depth: geometry.depth,
            override_redirect: attrs.override_redirect,
            root: geometry.root,
            width: geometry.width,
            height: geometry.height,
            border: geometry.border_width,
            same_screen: placement.same_screen,
            origin: Point::new(placement.dst_x.into(), placement.dst_y.into()),
        };
        live.validate(target, alpha.visual_id)?;
        Ok(live)
    };
    capture.observe_pending(
        buffered,
        || Ok(conn.poll_for_event_with_sequence()?),
        target,
        live,
        |before| {
            let mut formats = conn
                .setup()
                .pixmap_formats
                .iter()
                .filter(|format| format.depth == 32);
            let format = formats
                .next()
                .filter(|_| formats.next().is_none())
                .ok_or("unsupported depth-32 pixmap formats")?;
            let image = conn.get_image(
                ImageFormat::Z_PIXMAP,
                before.pixmap,
                0,
                0,
                160,
                160,
                u32::MAX,
            )?;
            let image_sequence = image.sequence_number();
            let image = image.reply()?;
            let image_at = at()?;
            let shape = conn.shape_get_rectangles(before.body, SK::INPUT)?;
            let shape_sequence = shape.sequence_number();
            let shape = shape.reply()?;
            let shape_at = at()?;
            Ok(NativeReplies {
                layout: Layout {
                    visual: alpha.visual_id,
                    pict_format: alpha.pict_format,
                    masks: [
                        alpha.blue_mask,
                        alpha.green_mask,
                        alpha.red_mask,
                        alpha.alpha_mask,
                    ],
                    shifts: [
                        alpha.blue_shift,
                        alpha.green_shift,
                        alpha.red_shift,
                        alpha.alpha_shift,
                    ],
                    format_depth: format.depth,
                    bpp: format.bits_per_pixel,
                    image_order: conn.setup().image_byte_order.into(),
                    pad: format.scanline_pad,
                    reply_depth: 0,
                    reply_visual: 0,
                    reply_bytes: 0,
                },
                image_sequence,
                image_at,
                image,
                shape_sequence,
                shape_at,
                shape,
            })
        },
    );
    runtime.managed.as_mut().expect("managed owner").evidence = Some(capture);
}

#[allow(clippy::too_many_arguments)]
fn run_probe(
    conn: &x11rb::rust_connection::RustConnection,
    screen: &x11rb::protocol::xproto::Screen,
    duration_secs: Option<u64>,
    atoms: &x11::monitors::LayoutAtoms,
    selected_monitor: u32,
    window: &mut ManagedProbeWindow,
    renderer: Option<&Renderer>,
    runtime: &mut ProbeRuntime,
    mut presentation: Option<&mut BodyPresentation<BodyProducer>>,
    mut direct: Option<(direct::NativeTarget<'_>, &mut dyn direct::Presenter)>,
    owner: &mut ControlWindow,
    initial_bounds: crate::geometry::ValidOriginBounds,
    initial_layout: x11::monitors::DesktopLayout,
    #[cfg(feature = "managed-supervisor-fixture")] alpha_visual: x11::visual::AlphaVisualInfo,
) -> Result<(), HostError> {
    let root = screen.root;
    let layer_atoms = LayerAtoms::intern(conn)?;
    let visibility_atoms = x11::visibility::VisibilityAtoms::intern(conn)?;
    runtime.carry.layout(&initial_layout);
    let mut usable_area = initial_layout.usable_area();
    let mut current_desktop = initial_layout.current_desktop;
    let mut bounds = initial_bounds;
    let mut buffered_event = None;
    let duration_deadline = probe_duration_deadline(Instant::now(), duration_secs)?;
    let mut last_direct_visibility = None;
    let mut direct_startup_deadline = None;
    let mut direct_rate_changed = false;
    // Every native failure, including all Event::Error sites and poll/read/
    // dispatch failures, leaves through this boundary before global cleanup.
    // Intentional lifecycle exits use the existing ProbeTermination separately.
    let mut outcome = (|| loop {
        let now = Instant::now();
        if duration_deadline.is_some_and(|dl| now >= dl) {
            // Ordered owner cleanup publishes Closing before layer/input teardown.
            return Ok(Some(ProbeTermination::DurationExpired));
        }
        if runtime.carry.reopen {
            use x11rb::protocol::xproto::ConnectionExt;
            let sync = conn.no_operation()?;
            let seq = sync.sequence_number();
            sync.check()?;
            if !runtime.input_fence.blocked && runtime.input_fence.enabled_after.is_some() {
                runtime.input_fence.enabled_after = Some(seq);
            }
            runtime.carry.reopen = false;
        }
        if runtime.carry.repair && owner.active().is_none() && !runtime.display.blocked() {
            runtime.carry.repair = false;
            if runtime.body == BodyAvailability::Ready && runtime.correction.is_none() {
                if window.verified_visible(conn, current_desktop, atoms.wm_desktop)? {
                    runtime.placement(conn, root, window, &bounds)?;
                } else {
                    runtime.native_unavailable(conn, window)?;
                }
            }
        }
        if direct.is_some() {
            let hint = buffered_event
                .as_ref()
                .and_then(|(e, _)| runtime.display.notification(e));
            if hint.is_some() {
                buffered_event = None;
            }
            runtime.display_check(conn, window, false, hint)?;
            if runtime.body == BodyAvailability::Destroyed {
                return Ok(None);
            }
            let state = runtime.direct.as_ref().unwrap();
            if state.prepared && state.startup_sample_deadline.is_some_and(|t| now >= t) {
                runtime.display_check(conn, window, true, None)?;
                return Err("Direct initial map exceeded the startup sampling deadline".into());
            }
            let service = runtime.display.reconciling()
                && !runtime.display.absent()
                && owner.active().is_none()
                && runtime.layers.pending().is_none();
            runtime.display.budget.run(Instant::now(), service);
            if !service
                && (runtime.display.blocked()
                    || owner.active().is_some()
                    || !runtime.input_obligations_settled())
            {
                runtime
                    .direct
                    .as_mut()
                    .unwrap()
                    .retirement_service(now, false);
            }
        }
        if owner.is_starting() && direct_startup_deadline.is_some_and(|deadline| now >= deadline) {
            runtime.display_check(conn, window, true, None)?;
            return Err(
                "Direct initial map, checked coverage or first returned present timed out".into(),
            );
        }
        if direct.is_some() && last_direct_visibility != Some(runtime.body) {
            loud!(
                Out,
                "[DIRECT] Host body availability={:?} at {now:?}",
                runtime.body
            );
            last_direct_visibility = Some(runtime.body);
        }
        if let Some((Event::Error(error), _)) = &buffered_event {
            return Err(Fault::X11Io.attach(format!("Asynchronous X11 error: {error:?}")));
        }
        service_owner_operation(
            owner,
            &mut NativeVisibility {
                recover_owner: None,
                conn,
                root,
                atoms: &visibility_atoms,
                layout_atoms: atoms,
                selected_monitor,
                window,
                runtime,
                bounds: &mut bounds,
                area: &mut usable_area,
            },
        )?;
        if runtime.body == BodyAvailability::Destroyed {
            return Ok(None);
        }
        if runtime.flight_superseded(owner.active().is_some()) {
            runtime.end_flight(window, "superseded")?;
        }
        runtime.refresh_frame_eligibility(Instant::now(), window, owner.active().is_some())?;
        if local_layer_service_allowed(owner.active())
            && runtime
                .layers
                .deadline()
                .is_some_and(|deadline| now >= deadline)
        {
            service_layer(
                conn,
                &layer_atoms,
                root,
                window.window,
                &mut runtime.layers,
                None,
            )?;
        }
        // Here owns geometry and cancellation until completion. Its correction
        // lives under ActiveOperation, never the ordinary movement controller.
        if !owner.active().is_some_and(remote_owns_placement) {
            // Confirmation is bounded even during sustained incoming event traffic.
            if let Some((_, deadline)) = runtime.correction {
                if now >= deadline {
                    if !window.is_viewable(conn)? {
                        runtime.native_unavailable(conn, window)?;
                        #[cfg(feature = "managed-supervisor-fixture")]
                        runtime.progress_managed(Instant::now, duration_deadline)?;
                        continue;
                    }
                    let actual = runtime.look_at_window(window, conn, root)?;
                    if actual.size() != runtime.committed_size()? {
                        runtime.invalidate_frame_and_fence(conn, window);
                        return Err(
                            Fault::BodyResized.attach("Body resized during bounds correction")
                        );
                    }
                    runtime.check_correction(now, actual.origin(), &bounds)?;
                    runtime.settle_window(window);
                    if !runtime.display.blocked() {
                        runtime.placement(conn, root, window, &bounds)?;
                    }
                }
            } else {
                let window_id = window.window;
                let expected = runtime.committed_size();
                let confirmation = runtime.check_confirmation_timeout_with(
                    window,
                    Instant::now,
                    || {
                        let actual = ManagedProbeWindow::query_window_actual_root_geometry(
                            conn, window_id, root,
                        )?;
                        if actual.size() != *expected.as_ref().map_err(|error| error.to_string())? {
                            return Err(Fault::BodyResized
                                .attach("Body resized during movement verification"));
                        }
                        Ok((actual.origin(), actual.size()))
                    },
                    |pointer| {
                        pointer
                            .release_if_held(conn, x11rb::CURRENT_TIME)
                            .map(|_| ())
                    },
                );
                if let Err(error) = confirmation {
                    runtime.invalidate_frame_and_fence(conn, window);
                    return Err(error);
                }
                if runtime.menu.is_some()
                    && !matches!(
                        runtime.interaction.state(),
                        InteractionState::MenuOpen { .. }
                    )
                {
                    runtime.cancel(conn, window, "movement confirmation cancellation")?;
                }
                if runtime.interaction.active_button().is_none() {
                    runtime.safety.clear();
                }
            }
            if runtime.safety.deadline.is_some_and(|dl| now >= dl) {
                let button = runtime
                    .interaction
                    .active_button()
                    .ok_or("Safety timer without an initiating button")?;
                let (sequence, buttons) = crate::x11::pointer::button_state(conn, root)?;
                runtime.safety.observed_buttons(
                    button,
                    buttons,
                    !runtime.interaction.has_left_gesture(),
                    sequence,
                );
            }
        }

        if owner.active().is_none()
            && !runtime.display.blocked()
            && runtime.display.pending.is_none()
            && runtime.input_fence.blocked
            && runtime.body == BodyAvailability::Ready
        {
            restore_deferred_input(&mut NativeVisibility {
                recover_owner: None,
                conn,
                root,
                atoms: &visibility_atoms,
                layout_atoms: atoms,
                selected_monitor,
                window,
                runtime,
                bounds: &mut bounds,
                area: &mut usable_area,
            })?;
        }
        if direct.is_none() {
            publish_ready_if(runtime.body, || owner.publish_ready(conn))?;
        }
        // Service one bounded worker turn before any of the batch continuations.
        // Host deadlines and immediate host termination retain precedence.
        #[cfg(feature = "managed-supervisor-fixture")]
        let fallback_before_batch = runtime.cpu_fallback.selected();
        #[cfg(feature = "managed-supervisor-fixture")]
        let batch = runtime.progress_before_event_batch(
            Instant::now,
            duration_deadline,
            &mut buffered_event,
            || Ok(conn.poll_for_event_with_sequence()?),
        )?;
        #[cfg(not(feature = "managed-supervisor-fixture"))]
        let batch = drain_events_bounded(&mut buffered_event, 64, || {
            conn.poll_for_event_with_sequence()
        })?;
        let mut batch = batch.into_iter().peekable();
        while let Some((event, sequence)) = batch.next() {
            runtime.offer_event(&event, root);
            if let Some(point) = runtime.drag_save.take() {
                NativeVisibility {
                    recover_owner: None,
                    conn,
                    root,
                    atoms: &visibility_atoms,
                    layout_atoms: atoms,
                    selected_monitor,
                    window,
                    runtime,
                    bounds: &mut bounds,
                    area: &mut usable_area,
                }
                .snapshot_position(owner, Some(point))?;
            }
            if direct.is_some() {
                // Coalesce contiguous notifications without crossing a
                // lifecycle/input event or losing a transient activation.
                let mut hint = runtime.display.notification(&event);
                if let Some(positive) = &mut hint {
                    while let Some(next) = batch
                        .peek()
                        .and_then(|(e, _)| runtime.display.notification(e))
                    {
                        *positive |= next;
                        batch.next();
                    }
                }
                runtime.display_check(conn, window, false, hint)?;
                if hint.is_some() {
                    continue;
                }
                if runtime.display.blocked() || runtime.display.layout {
                    let layout = relevant_layout_event(&event, root, window.window, atoms);
                    let relevant =
                        visibility_event(&event, root, window.window, &visibility_atoms, atoms);
                    let repaint = matches!(&event,Event::Expose(e) if e.window==window.window);
                    if relevant || repaint {
                        let invalidate = repaint
                            || matches!(&event, Event::UnmapNotify(_) | Event::MapNotify(_));
                        if runtime.display.invalidate_proof(layout, invalidate) {
                            runtime.fence_visibility_input(conn, window)?;
                        }
                    }
                    if let Event::MapNotify(e) = &event {
                        if runtime.genuine_pending_map(e, window.window, sequence) {
                            runtime.pending_map_input = None;
                            runtime.body = BodyAvailability::Validating;
                            runtime.display.wake = true;
                            continue;
                        }
                    }
                    if relevant && !matches!(&event, Event::DestroyNotify(_)) {
                        if !owner.is_starting()
                            && !owner.active().is_some_and(remote_owns_placement)
                        {
                            runtime.display_visibility(conn, window, &visibility_atoms, root)?;
                        }
                        if runtime.body == BodyAvailability::Destroyed {
                            return Ok(None);
                        }
                        if let Some(op) = owner.active_mut() {
                            mark_remote_observation(op, layout);
                        }
                        continue;
                    }
                    if repaint {
                        continue;
                    }
                }
            }
            if direct.is_some()
                && matches!(
                    &event,
                    Event::RandrScreenChangeNotify(_) | Event::RandrNotify(_)
                )
            {
                direct_rate_changed = true;
            }
            runtime.refresh_frame_eligibility(Instant::now(), window, owner.active().is_some())?;
            if owner.handle_event(conn, &event)? {
                return Ok(Some(ProbeTermination::ControlEndpointLost));
            }
            if route_owner_request(
                owner,
                &event,
                &mut NativeVisibility {
                    recover_owner: None,
                    conn,
                    root,
                    atoms: &visibility_atoms,
                    layout_atoms: atoms,
                    selected_monitor,
                    window,
                    runtime,
                    bounds: &mut bounds,
                    area: &mut usable_area,
                },
            )? {
                if runtime.body == BodyAvailability::Destroyed {
                    return Ok(None);
                }
                continue;
            }
            if let Event::Error(error) = &event {
                return Err(Fault::X11Io.attach(format!("Asynchronous X11 error: {error:?}")));
            }
            if remote_deadline(owner).is_some_and(|deadline| Instant::now() >= deadline) {
                service_owner_operation(
                    owner,
                    &mut NativeVisibility {
                        recover_owner: None,
                        conn,
                        root,
                        atoms: &visibility_atoms,
                        layout_atoms: atoms,
                        selected_monitor,
                        window,
                        runtime,
                        bounds: &mut bounds,
                        area: &mut usable_area,
                    },
                )?;
                if runtime.body == BodyAvailability::Destroyed {
                    return Ok(None);
                }
            }
            if route_here_evidence_event(
                owner.active_mut(),
                &event,
                root,
                window.window,
                &visibility_atoms,
                atoms,
            ) {
                if matches!(&event, Event::DestroyNotify(e) if e.window == window.window) {
                    window.window_resource.externally_destroyed();
                    runtime.unavailable(true);
                }
                if owner
                    .active()
                    .is_some_and(|op| op.command == control::Command::Recover)
                {
                    service_owner_operation(
                        owner,
                        &mut NativeVisibility {
                            recover_owner: None,
                            conn,
                            root,
                            atoms: &visibility_atoms,
                            layout_atoms: atoms,
                            selected_monitor,
                            window,
                            runtime,
                            bounds: &mut bounds,
                            area: &mut usable_area,
                        },
                    )?;
                    if runtime.body == BodyAvailability::Destroyed {
                        return Ok(None);
                    }
                }
                continue;
            }
            if let (Some(direct), Event::MapNotify(map)) = (&mut runtime.direct, &event) {
                if map.window == window.window
                    && map.event == window.window
                    && map.response_type & 0x80 == 0
                    && !map.override_redirect
                {
                    direct.request_redraw(Instant::now());
                }
            }
            if visibility_event(&event, root, window.window, &visibility_atoms, atoms) {
                if let Some(operation) = owner.active_mut() {
                    mark_remote_observation(
                        operation,
                        visibility_layout_interruption(&event, root, atoms),
                    );
                    if remote_owns_layer(operation) {
                        if remote_consumes_visibility_event(operation, &event, window.window) {
                            service_owner_operation(
                                owner,
                                &mut NativeVisibility {
                                    recover_owner: None,
                                    conn,
                                    root,
                                    atoms: &visibility_atoms,
                                    layout_atoms: atoms,
                                    selected_monitor,
                                    window,
                                    runtime,
                                    bounds: &mut bounds,
                                    area: &mut usable_area,
                                },
                            )?;
                            if runtime.body == BodyAvailability::Destroyed {
                                return Ok(None);
                            }
                            if matches!(&event, Event::UnmapNotify(e) if e.window == window.window)
                            {
                                // A delayed unmap is evidence, not unconditional
                                // cancellation. Real unavailability still settles input.
                                if !window.is_viewable(conn)? {
                                    runtime.fence_unavailable_input(conn, window)?;
                                }
                                continue;
                            }
                            if !relevant_layout_event(&event, root, window.window, atoms) {
                                continue;
                            }
                            // Ordinary layout safety still runs below.
                        }
                    } else {
                        if matches!(&event, Event::UnmapNotify(e) if e.window == window.window) {
                            runtime.native_unavailable(conn, window)?;
                        }
                        // E/F owns expected visibility and geometry notifications.
                        continue;
                    }
                }
                if owner.active().is_none()
                    && !runtime.display.blocked()
                    && runtime.input_fence.blocked
                    && !matches!(&event, Event::DestroyNotify(ev) if ev.window == window.window)
                {
                    restore_deferred_input(&mut NativeVisibility {
                        recover_owner: None,
                        conn,
                        root,
                        atoms: &visibility_atoms,
                        layout_atoms: atoms,
                        selected_monitor,
                        window,
                        runtime,
                        bounds: &mut bounds,
                        area: &mut usable_area,
                    })?;
                    if runtime.body == BodyAvailability::Destroyed {
                        return Ok(None);
                    }
                    continue;
                }
            }
            if runtime.rejects_body_event(&event, window.window, sequence) {
                continue;
            }
            if matches!(event, Event::ButtonPress(_) | Event::ButtonRelease(_)) {
                runtime.reset_pet_stroke();
            }
            // Preserve the original fatal diagnostic even if release/cleanup also fails.
            if let Event::Error(error) = &event {
                return Err(Fault::X11Io.attach(format!("Asynchronous X11 error: {error:?}")));
            }
            if local_layer_service_allowed(owner.active())
                && interrupts_layer(&event, root, window.window, atoms)
            {
                abort_layer(&mut runtime.layers, "layout or body lifecycle change");
            }
            if popup_lifecycle(
                &event,
                runtime.menu.as_ref().map(|popup| popup.input),
                sequence,
            ) {
                if let Event::DestroyNotify(_) = &event {
                    runtime
                        .menu
                        .as_ref()
                        .unwrap()
                        .window_resource
                        .externally_destroyed();
                }
                runtime.cancel(conn, window, "popup unavailable")?;
                continue;
            }
            if matches!(&event, Event::DestroyNotify(ev) if ev.window == window.window) {
                window.window_resource.externally_destroyed();
            }
            if runtime.apply_safety(Instant::now(), Some(sequence)) {
                runtime.cancel(
                    conn,
                    window,
                    "QueryPointer confirmed initiating button released",
                )?;
            }
            if matches!(&event, Event::UnmapNotify(ev)
                if ev.window == window.window && ev.event == window.window
                    && ev.response_type & 0x80 == 0)
            {
                runtime.native_unavailable(conn, window)?;
                continue;
            }
            let right_cancelled = matches!(&event, Event::ButtonPress(ev) if ev.event == window.window && ev.detail == 3)
                && runtime.interaction.has_left_gesture();
            if runtime.placement_closes_input()
                && matches!(&event,Event::ButtonPress(e)|Event::ButtonRelease(e) if e.event==window.window)
            {
                continue;
            }
            if matches!(&event, Event::ButtonPress(ev) if ev.event == window.window && ev.detail == 3 && !runtime.interaction.accepts_gesture_time(ev.time))
            {
                continue;
            }
            let layout_event = relevant_layout_event(&event, root, window.window, atoms);
            let ground_motion = runtime.ground_owns_motion();
            if !(layout_event && (runtime.carry.active() || runtime.flight.is_some())) {
                match runtime_movement::movement_interruption(
                    &event,
                    window.window,
                    right_cancelled,
                    layout_event,
                    ground_motion || runtime.flight.is_some(),
                    interrupts_pending_movement(&event, root, window.window, atoms),
                ) {
                    runtime_movement::MovementInterruption::CancelGesture => {
                        runtime.cancel(conn, window, "host or right-button interruption")?;
                    }
                    runtime_movement::MovementInterruption::Flush => {
                        runtime.flush_move(conn, window)?
                    }
                    runtime_movement::MovementInterruption::KeepCoalescing => {}
                }
            }
            if layout_event {
                let result = runtime.refresh_ordinary_layout(
                    conn,
                    window,
                    root,
                    atoms,
                    selected_monitor,
                    runtime_movement::LayoutPlacement {
                        area: &mut usable_area,
                        bounds: &mut bounds,
                        current_desktop: &mut current_desktop,
                        ground_motion,
                    },
                );
                if let Err(e) = result {
                    if !runtime.defer_layout_loss(conn, window, &e)? {
                        return Err(e);
                    }
                }
                continue;
            }
            if layer_property_event(&event, window.window, &layer_atoms) {
                if local_layer_service_allowed(owner.active())
                    && matches!(
                        runtime.body,
                        BodyAvailability::Ready | BodyAvailability::Validating
                    )
                {
                    let previous_layer = runtime.layers.observed;
                    service_layer(
                        conn,
                        &layer_atoms,
                        root,
                        window.window,
                        &mut runtime.layers,
                        None,
                    )?;
                    if runtime.layers.observed.is_some()
                        && runtime.layers.observed != previous_layer
                    {
                        runtime.end_flight(window, "layer changed")?;
                        runtime.interrupt_intent("layer changed")?;
                        runtime.interrupt_ground(window);
                    }
                }
                continue;
            }
            if matches!(&event, Event::PropertyNotify(ev) if ev.window == root && ev.atom == layer_atoms.supported)
            {
                if !local_layer_service_allowed(owner.active()) {
                    continue;
                }
                service_layer_support_event_with(
                    &mut runtime.layers,
                    || layer_atoms.read_support(conn, root),
                    |layers| service_layer(conn, &layer_atoms, root, window.window, layers, None),
                    Instant::now,
                )?;
                continue;
            }
            if let Some(popup) = runtime.menu.as_ref() {
                if let Event::Expose(ev) = &event {
                    if ev.window == popup.window && ev.count == 0 {
                        popup.paint(conn, runtime.interaction.state())?;
                        continue;
                    }
                }
                if let Some((event_window, time, root_point, same_screen, synthetic)) =
                    pointer_event(&event)
                {
                    if popup.input.accepts(
                        event_window,
                        runtime.menu_generation,
                        sequence,
                        synthetic,
                    ) {
                        let hit = popup.hit(root_point, same_screen);
                        let previous = runtime.interaction.active_button();
                        let action = match &event {
                            Event::MotionNotify(_) => {
                                runtime.interaction.menu_motion(hit, time);
                                HostAction::None
                            }
                            Event::ButtonPress(ev) => {
                                runtime.interaction.menu_press(
                                    ev.detail,
                                    hit,
                                    time,
                                    held_buttons(ev.state),
                                );
                                HostAction::None
                            }
                            Event::ButtonRelease(ev) => runtime.interaction.menu_release(
                                ev.detail,
                                hit,
                                time,
                                buttons_after_release(ev.state, ev.detail),
                            ),
                            _ => HostAction::None,
                        };
                        runtime.sync_safety(previous);
                        if let HostAction::CloseMenu { time, outcome } = action {
                            let body = window.window;
                            let daily = runtime.preferences.is_some();
                            if runtime.complete_menu_with(
                                window,
                                outcome,
                                |pointer| pointer.release_if_held(conn, time).map(|_| ()),
                                |popup| popup.destroy(conn),
                                |layers, target| {
                                    if daily {
                                        return Ok(());
                                    }
                                    local_layer_after_menu_with(
                                        owner.active().is_some(),
                                        target,
                                        || {
                                            service_layer(
                                                conn,
                                                &layer_atoms,
                                                root,
                                                body,
                                                layers,
                                                Some(target),
                                            )
                                        },
                                    )
                                },
                            )? {
                                return Ok(None);
                            }
                            if daily && runtime.daily_menu(owner, window, outcome)? {
                                continue;
                            }
                            if let MenuOutcome::Semantic(item) = outcome {
                                runtime.admit_popup_action(
                                    window,
                                    bounds,
                                    owner.active().is_some() || owner.is_starting(),
                                    item,
                                    direct.as_ref().map(|(_, presenter)| {
                                        &**presenter as &dyn direct::Presenter
                                    }),
                                )?;
                            }
                        }
                    }
                    continue;
                }
            }
            match event {
                Event::MapNotify(ev)
                    if runtime.map_input_pending_for(&ev, window.window, sequence) =>
                {
                    if owner.active().is_some_and(remote_owns_layer) {
                        continue;
                    }
                    if runtime.display_check(conn, window, true, None)? {
                        runtime.pending_map_input = None;
                        runtime.body = BodyAvailability::Validating;
                        continue;
                    }
                    #[cfg(feature = "managed-supervisor-fixture")]
                    if runtime.managed.is_some() {
                        runtime.interrupt_frame_eligibility(Instant::now())?;
                    }
                    runtime.ground_evaluation_needed();
                    runtime.cancel(conn, window, "map verification")?;
                    let layout =
                        match query_desktop_layout(conn, root, atoms, Some(selected_monitor)) {
                            Ok(l) => l,
                            Err(e) if runtime.defer_layout_loss(conn, window, &e)? => {
                                runtime.pending_map_input = None;
                                runtime.body = BodyAvailability::Validating;
                                continue;
                            }
                            Err(e) => return Err(e),
                        };
                    usable_area = layout.usable_area();
                    current_desktop = layout.current_desktop;
                    let next_bounds = layout.policy.resting(runtime.committed_size()?)?;
                    runtime.observe_routine_bounds(bounds, next_bounds);
                    bounds = next_bounds;
                    if direct.is_some() {
                        runtime.carry.layout(&layout);
                        runtime.display.observe_workarea(&layout);
                    }
                    if window.verified_visible(conn, layout.current_desktop, atoms.wm_desktop)? {
                        // The initial checked blit can precede the WM's actual map.
                        // Paint the same committed frame now that the body is viewable.
                        repaint_body(runtime, renderer, conn, window)?;
                        runtime.body = BodyAvailability::Validating;
                        runtime.placement(conn, root, window, &bounds)?;
                        // Openbox can require a checked post-map SHAPE update.
                        // If placement needed a correction, the ordinary fenced
                        // restore path will do this only after confirmation.
                        let direct_body = runtime.direct.is_some();
                        if runtime.display_check(conn, window, true, None)? {
                            continue;
                        }
                        if let Err(error) = runtime.synchronize_placed_map_input_with(
                            &ev,
                            window,
                            sequence,
                            |region| restore_body_region(conn, window.window, region, direct_body),
                        ) {
                            runtime.invalidate_frame_and_fence(conn, window);
                            return Err(error);
                        }
                        if runtime.display_check(conn, window, true, None)? {
                            continue;
                        }
                        loud!(
                            Out,
                            "[PLACEMENT] Verified map at {}",
                            window.confirmed_origin()
                        );
                        service_layer(
                            conn,
                            &layer_atoms,
                            root,
                            window.window,
                            &mut runtime.layers,
                            None,
                        )?;
                    } else {
                        runtime.native_unavailable(conn, window)?;
                    }
                }
                Event::DestroyNotify(ev) if ev.window == window.window => {
                    window.window_resource.externally_destroyed();
                    runtime.unavailable(true);
                    same!(Out, "[LIFECYCLE] Body externally destroyed; shutting down");
                    return Ok(None);
                }
                Event::ConfigureNotify(ev) if ev.window == window.window => {
                    if matches!(
                        runtime.body,
                        BodyAvailability::Unavailable | BodyAvailability::AwaitingMap
                    ) {
                        continue;
                    }
                    let target_was_pending = runtime.ordinary_target_pending(window);
                    match window.handle_configure_notify(
                        conn,
                        root,
                        runtime.committed_size()?,
                        &ev,
                        runtime.verifies_notifications(),
                    )? {
                        ConfigureReconciliation::UnexpectedSizeChange { expected, actual } => {
                            runtime.invalidate_frame_and_fence(conn, window);
                            return Err(Fault::BodyResized.attach(format!(
                                "WM altered body dimensions: expected {expected}, actual {actual}"
                            )));
                        }
                        reconciliation => {
                            if let Some(reason) = runtime.settle_ordinary_notification(
                                window,
                                reconciliation,
                                target_was_pending,
                                Instant::now(),
                            )? {
                                runtime.cancel(conn, window, reason)?;
                            }
                        }
                    }
                }
                Event::EnterNotify(ev) if ev.event == window.window => {
                    runtime.stroke_crossing(&ev, root, true, Instant::now())
                }
                Event::LeaveNotify(ev) if ev.event == window.window => {
                    runtime.stroke_crossing(&ev, root, false, Instant::now())
                }
                Event::MotionNotify(ev) if ev.event == window.window => {
                    runtime.stroke_motion(
                        window,
                        bounds,
                        owner.active().is_some() || owner.is_starting(),
                        &ev,
                        root,
                        Instant::now(),
                        direct
                            .as_ref()
                            .map(|(_, presenter)| &**presenter as &dyn direct::Presenter),
                    )?;
                    if !runtime.accepts_input() {
                        continue;
                    }
                    runtime.accept_motion(&ev);
                    let was_dragging = runtime.interaction.is_dragging();
                    let pointer = Point::new(ev.root_x.into(), ev.root_y.into());
                    if was_dragging
                        && runtime.carry.active()
                        && runtime.interaction.accepts_gesture_time(ev.time)
                    {
                        runtime.grip_motion(pointer, bounds, false)?;
                        continue;
                    }
                    if let HostAction::MoveWindow { target } = runtime.interaction.handle_motion(
                        Point::new(ev.root_x.into(), ev.root_y.into()),
                        ev.time,
                        &bounds,
                    ) {
                        if !was_dragging {
                            if !runtime.grip_motion(pointer, bounds, true)? {
                                runtime.reset_intent_standing("drag started")?;
                            }
                            if let Some(routine) = &mut runtime.brain.routine {
                                routine.placement(None);
                            }
                            if runtime.carry.active() {
                                runtime
                                    .trace_confirmation(window.confirmed_origin(), Instant::now());
                            } else {
                                kept!(
                                    Out,
                                    Kept::DragStarted,
                                    "[INPUT] Drag started; target origin {target}"
                                );
                            }
                        }
                        if !runtime.carry.active() {
                            runtime.pending_move = Some(target);
                        }
                    }
                }
                Event::ButtonPress(ev) if ev.event == window.window && runtime.accepts_input() => {
                    runtime.body_press_with(
                        window,
                        &ev,
                        root,
                        right_cancelled,
                        Instant::now,
                        |_, window| window.query_actual_root_origin(conn, root),
                        |window, time| grab_pointer(conn, window.window, time),
                        (direct.as_ref()).map(|(_, p)| &**p as &dyn direct::Presenter),
                    )?;
                    if runtime.wants_throw() {
                        let layout = x11::monitors::query_throw_layout(conn, root)?;
                        runtime.begin_throw(
                            ev.time,
                            Point::new(ev.root_x.into(), ev.root_y.into()),
                            layout,
                        );
                    }
                }
                Event::ButtonRelease(ev) if ev.event == window.window => {
                    if ev.response_type & 0x80 != 0 {
                        continue;
                    }
                    if matches!(
                        runtime.interaction.state(),
                        InteractionState::RightPressed { .. }
                    ) {
                        let previous = runtime.interaction.active_button();
                        let anchor = Point::new(ev.root_x.into(), ev.root_y.into());
                        let on_body = if ev.same_screen && runtime.accepts_input() {
                            let shown = window.query_actual_root_origin(conn, root)?;
                            runtime.body_hit_from_desktop(anchor, shown)
                        } else {
                            false
                        };
                        let action = runtime.interaction.handle_opening_release(
                            ev.detail,
                            ev.time,
                            buttons_after_release(ev.state, ev.detail),
                            anchor,
                            on_body,
                        );
                        runtime.sync_safety(previous);
                        if let HostAction::OpeningFinished { time, anchor } = action {
                            runtime.pointer.automatic_right_finished()?;
                            if let Some(anchor) = anchor {
                                runtime.open_menu(
                                    conn,
                                    screen,
                                    window,
                                    usable_area,
                                    anchor,
                                    time,
                                )?;
                            }
                        }
                        continue;
                    }
                    if ev.detail != 1 {
                        continue;
                    }
                    runtime.cancel_interrupted_left_release_with(window, ev.time, |pointer| {
                        pointer.release_if_held(conn, ev.time).map(|_| ())
                    })?;
                    let on_body = ev.same_screen
                        && runtime.body_hit(canvas_from_surface(ev.event_x, ev.event_y));
                    let throw = runtime.finish_throw(&ev);
                    let action = runtime.interaction.handle_left_release_on_body(
                        Point::new(ev.root_x.into(), ev.root_y.into()),
                        on_body,
                        ev.time,
                        &bounds,
                    );
                    match action {
                        HostAction::ReleaseGrabAndMoveWindow { time, target } => {
                            runtime.forget_click();
                            let query = || x11::monitors::query_throw_layout(conn, root);
                            let measured = throw.map_or_else(
                                || Ok(Err(runtime_flight::Refusal::Gentle)),
                                |throw| throw.measure(&ev, query),
                            )?;
                            let target = runtime.release_or_launch(
                                Point::new(ev.root_x.into(), ev.root_y.into()),
                                target,
                                measured,
                            )?;
                            if target != window.requested_origin() {
                                runtime.move_window(window, target, |window, target| {
                                    window.configure_position(conn, target)
                                })?;
                                if runtime.carry.active()
                                    || runtime
                                        .intent
                                        .as_ref()
                                        .is_some_and(intentional::Intentional::exiting)
                                {
                                    runtime.carry.trace_request(target);
                                }
                            }
                            runtime.pointer.release_if_held(conn, time)?;
                            runtime.safety.clear();
                            runtime.finish_drag_placement(window, target, Instant::now());
                            kept!(
                                Out,
                                Kept::DragReleased,
                                "[INPUT] Drag released at requested origin {target}"
                            );
                        }
                        HostAction::ReleaseGrabAndToggleColor { time } => {
                            runtime.pointer.release_if_held(conn, time)?;
                            runtime.safety.clear();
                            if let Some((_, presenter)) = direct.as_ref() {
                                // Direct semantic path: classified tap -> Poke, never color.
                                runtime.release_click(
                                    window,
                                    bounds,
                                    owner.active().is_some() || owner.is_starting(),
                                    ev.time,
                                    Some(&**presenter as &dyn direct::Presenter),
                                )?;
                            } else if let Some(presentation) = presentation.as_deref_mut() {
                                if let Some(palette) = presentation.click_palette() {
                                    runtime.present_frame(
                                        conn,
                                        window,
                                        renderer.expect("CPU renderer"),
                                        presentation,
                                        FrameKind::Redraw,
                                        owner.active().is_some(),
                                    )?;
                                    loud!(Out, "[INPUT] Click completed: {}", palette.name());
                                }
                            }
                        }
                        HostAction::ReleaseGrab { time } => {
                            runtime.forget_click();
                            runtime.pointer.release_if_held(conn, time)?;
                            runtime.safety.clear();
                        }
                        _ => {}
                    }
                    if on_body {
                        let hand = Point::new(ev.root_x.into(), ev.root_y.into());
                        runtime.hand_released(hand, Instant::now());
                    }
                }
                Event::Expose(ev) if ev.window == window.window && ev.count == 0 => {
                    #[cfg(feature = "managed-supervisor-fixture")]
                    if let Some(managed) = &mut runtime.managed {
                        managed.record(Kind::Expose, None, None);
                    }
                    repaint_body(runtime, renderer, conn, window)?;
                }
                Event::ClientMessage(ev) if wm_delete_event(&ev, window) => {
                    return Ok(Some(ProbeTermination::WmClose));
                }
                Event::Error(error) => {
                    return Err(Fault::X11Io.attach(format!("Asynchronous X11 error: {error:?}")))
                }
                _ => {} // LeaveNotify never cancels a stationary hold.
            }
        }

        runtime.expire_click();

        if let Some(point) = runtime.drag_save.take() {
            NativeVisibility {
                recover_owner: None,
                conn,
                root,
                atoms: &visibility_atoms,
                layout_atoms: atoms,
                selected_monitor,
                window,
                runtime,
                bounds: &mut bounds,
                area: &mut usable_area,
            }
            .snapshot_position(owner, Some(point))?;
        }
        // Notifications in this batch can make visibility work actionable without leaving
        // another event to wake the socket. Settle that work before any wait.
        service_owner_operation(
            owner,
            &mut NativeVisibility {
                recover_owner: None,
                conn,
                root,
                atoms: &visibility_atoms,
                layout_atoms: atoms,
                selected_monitor,
                window,
                runtime,
                bounds: &mut bounds,
                area: &mut usable_area,
            },
        )?;
        if runtime.body == BodyAvailability::Destroyed {
            return Ok(None);
        }
        if direct.is_none() {
            publish_ready_if(runtime.body, || owner.publish_ready(conn))?;
        }
        if let Some(popup) = runtime.menu.as_mut() {
            popup.repaint_if_changed(conn, runtime.interaction.state())?;
        }
        // Look one event ahead before the batch-end flush. An interruption at the
        // batch boundary must discard the coalesced move just like one within a batch.
        if let Some((event, sequence)) = conn.poll_for_event_with_sequence()? {
            if runtime.display.notification(&event).is_some() {
                buffered_event = Some((event, sequence));
                continue;
            }
            if owner.handle_event(conn, &event)? {
                return Ok(Some(ProbeTermination::ControlEndpointLost));
            }
            if route_owner_request(
                owner,
                &event,
                &mut NativeVisibility {
                    recover_owner: None,
                    conn,
                    root,
                    atoms: &visibility_atoms,
                    layout_atoms: atoms,
                    selected_monitor,
                    window,
                    runtime,
                    bounds: &mut bounds,
                    area: &mut usable_area,
                },
            )? {
                if runtime.body == BodyAvailability::Destroyed {
                    return Ok(None);
                }
                continue;
            }
            if runtime.rejects_body_event(&event, window.window, sequence) {
                runtime.offer_event(&event, root);
                continue;
            }
            if runtime.apply_safety(Instant::now(), Some(sequence)) {
                runtime.cancel(
                    conn,
                    window,
                    "QueryPointer confirmed initiating button released",
                )?;
            }
            let interrupted = owner.is_lifecycle_event(&event)
                || interrupts_pending_movement(&event, root, window.window, atoms);
            buffered_event = Some((event, sequence));
            if runtime.pending_move.is_some() {
                runtime.display_check(conn, window, false, None)?;
            }
            if !interrupted && runtime.display.pending.is_none() && !runtime.display.blocked() {
                runtime.flush_move(conn, window)?;
            }
            continue;
        }
        if runtime.apply_safety(Instant::now(), None) {
            runtime.cancel(
                conn,
                window,
                "QueryPointer confirmed initiating button released",
            )?;
            continue;
        }
        if direct.is_some() {
            runtime.display_check(conn, window, false, None)?;
            runtime.settle_return(false)?;
        }
        runtime.flush_move(conn, window)?;
        conn.flush()?;
        // reply()/check() can have buffered events. Process them before a safety observation
        // or socket wait, preserving ordinary release and fresh-press ordering across batches.
        if let Some(event) = conn.poll_for_event_with_sequence()? {
            buffered_event = Some(event);
            continue;
        }
        #[cfg(feature = "managed-supervisor-fixture")]
        let gpu_turn = runtime.managed.is_some() && !runtime.cpu_fallback.selected();
        #[cfg(not(feature = "managed-supervisor-fixture"))]
        let gpu_turn = false;
        #[cfg(feature = "managed-supervisor-fixture")]
        if gpu_turn {
            let renderer = renderer.expect("managed renderer");
            let presentation = presentation.as_deref_mut().expect("managed presentation");
            let body = window.window;
            let maximum_request_bytes = runtime.animated_shape_limit.expect("fixture canvas limit");
            let committed = runtime.managed_presentation_turn(
                window,
                presentation,
                duration_deadline,
                || owner.active().is_some(),
                || remote_deadline(owner),
                Instant::now,
                &mut buffered_event,
                || Ok(conn.poll_for_event_with_sequence()?),
                |frames, request, frame, input, pointer, admit| {
                    let mut coverage = AnimatedCoverage {
                        input,
                        pointer,
                        maximum_request_bytes,
                        set_input: |rectangles| {
                            x11::shape::set_body_input_rectangles(conn, body, rectangles)
                        },
                        release: || x11::pointer::ungrab_pointer(conn, x11rb::CURRENT_TIME),
                    };
                    renderer.present_conditionally(
                        conn,
                        body,
                        frames,
                        request,
                        frame,
                        &mut coverage,
                        admit,
                    )
                },
                |runtime, window| runtime.fence_visibility_input(conn, window),
            )?;
            if committed {
                observe_managed_commitment(
                    conn,
                    runtime,
                    window,
                    renderer,
                    owner,
                    root,
                    alpha_visual,
                    &mut buffered_event,
                );
            }
            // Checked native requests can have filled x11rb's event buffer
            // even when the underlying socket is no longer readable.
            if buffered_event.is_none() {
                if let Some(event) = conn.poll_for_event_with_sequence()? {
                    buffered_event = Some(event);
                }
            }
        }
        let host_deadline = probe_deadline(runtime, duration_deadline)
            .into_iter()
            .chain(remote_deadline(owner))
            .min();
        let mut direct_deadline = None;
        let mut movement_deadline = None;
        let mut routine_deadline = None;
        runtime.debug_check_follower(window);
        let owner_busy = owner.active().is_some();
        let display_can_service =
            !owner_busy && runtime.layers.pending().is_none() && runtime.correction.is_none();
        if let Some((target, presenter)) = direct.as_mut() {
            let now = Instant::now();
            if host_deadline.is_some_and(|deadline| now >= deadline) {
                continue;
            }
            if runtime.display.installed {
                if !runtime.input_fence.blocked && runtime.display.redrawn && display_can_service {
                    runtime.display.finish();
                    if let Some(input) = &mut runtime.developer_input {
                        input.reject_buffered()
                    }
                    runtime.ground_evaluation_needed();
                    kept!(
                        Err,
                        Kept::DisplayRestored,
                        "[DIRECT] Display restored at {now:?}"
                    );
                    continue;
                }
                runtime.display.installed = false;
                runtime.display.redrawn = false;
            }
            if runtime.display.absent() || runtime.display.reconciling() {
                if !owner.is_starting() {
                    runtime.developer_turn(
                        window,
                        bounds,
                        true,
                        Some(owner),
                        Some(&**presenter as &dyn direct::Presenter),
                    )?;
                }
                if !runtime.display.absent() && display_can_service {
                    runtime.display.budget.run(Instant::now(), true);
                    let mut host = NativeVisibility {
                        conn,
                        root,
                        atoms: &visibility_atoms,
                        layout_atoms: atoms,
                        selected_monitor,
                        window,
                        runtime,
                        bounds: &mut bounds,
                        area: &mut usable_area,
                        recover_owner: None,
                    };
                    if host.reconcile(availability::WakeTurn {
                        owner,
                        target: *target,
                        presenter: &mut **presenter,
                        desktop: &mut current_desktop,
                        buffered: &mut buffered_event,
                        host_deadline,
                        startup: direct_startup_deadline,
                    })? {
                        continue;
                    }
                }
            } else if runtime.direct.as_ref().unwrap().retiring() {
                if !owner.is_starting() {
                    runtime.developer_turn(
                        window,
                        bounds,
                        owner_busy,
                        Some(owner),
                        Some(&**presenter as &dyn direct::Presenter),
                    )?;
                    if !owner_busy && owner.active().is_some() {
                        continue;
                    }
                }
                if display_can_service
                    && runtime.body_input_ready()
                    && runtime.input_obligations_settled()
                    && window.in_flight_moves.is_empty()
                {
                    if runtime.retire_turn(conn, window, &mut **presenter, &mut buffered_event)? {
                        continue;
                    }
                } else {
                    runtime.display.retry = None;
                    runtime
                        .direct
                        .as_mut()
                        .unwrap()
                        .retirement_service(now, false);
                }
            } else {
                if direct_rate_changed && !owner_busy {
                    direct_rate_changed = false;
                    let refresh =
                        match x11::monitors::retained_refresh(conn, root, selected_monitor) {
                            Ok(hz) => hz,
                            Err(e) if runtime.defer_layout_loss(conn, window, &e)? => continue,
                            Err(e) => return Err(e),
                        };
                    let state = runtime.direct.as_mut().expect("direct state");
                    let period = state.configure_rate(refresh)?;
                    runtime.frame_timing.rearm_direct(Instant::now(), period)?;
                    // RandR replies can buffer host events too.
                    continue;
                }
                if owner.is_starting() && runtime.direct_startup_ready(window) {
                    if runtime.display_check(conn, window, true, None)? {
                        continue;
                    }
                    owner.verify_startup_ownership(conn)?;
                    if let Some(event) = conn.poll_for_event_with_sequence()? {
                        buffered_event = Some(event);
                        continue;
                    }
                    let now = Instant::now();
                    if host_deadline.is_none_or(|deadline| now < deadline)
                        && direct_startup_deadline.is_none_or(|deadline| now < deadline)
                    {
                        owner.publish_ready(conn)?;
                        runtime.startup = runtime
                            .preferences
                            .as_ref()
                            .and_then(|p| Startup::new(p, Instant::now()));
                        runtime.ground_evaluation_needed();
                        direct_startup_deadline = None;
                        loud!(Out, "[DIRECT] Startup Ready published at {now:?}");
                        // The last line that can still tell anything of her.
                        diagnostics::ready();
                    }
                    continue;
                }

                if runtime.carry.returning()
                    && runtime.movement_owner == runtime_movement::MovementOwner::None
                    && !owner.is_starting()
                    && runtime.direct_interaction_admitted(window, owner_busy, false)
                    && runtime
                        .direct
                        .as_ref()
                        .is_some_and(|s| s.presented && !s.retiring())
                {
                    if runtime
                        .return_step(window, Instant::now(), |w, p| w.configure_position(conn, p))?
                    {
                        conn.flush()?;
                        buffered_event = conn.poll_for_event_with_sequence()?;
                        continue;
                    }
                    movement_deadline = runtime.return_due();
                }
                if runtime.flight.is_some()
                    && runtime.movement_owner == runtime_movement::MovementOwner::None
                    && !owner.is_starting()
                    && runtime.direct_interaction_admitted(window, owner_busy, false)
                {
                    if runtime
                        .flight_step(window, Instant::now(), |w, p| w.configure_position(conn, p))?
                    {
                        conn.flush()?;
                        buffered_event = conn.poll_for_event_with_sequence()?;
                        continue;
                    }
                    movement_deadline = runtime.flight_due();
                }
                let movement_ready =
                    runtime.settled_movement_ready(window, !owner.is_starting(), owner_busy);
                if runtime.ground_eligible(window, !owner.is_starting(), owner_busy) {
                    let body = window.window;
                    if runtime.evaluate_ground_with(
                        window,
                        &bounds,
                        || {
                            let actual = ManagedProbeWindow::query_window_actual_root_geometry(
                                conn, body, root,
                            )?;
                            buffered_event = conn.poll_for_event_with_sequence()?;
                            if buffered_event.is_some()
                                || host_deadline.is_some_and(|deadline| Instant::now() >= deadline)
                            {
                                return Ok(None);
                            }
                            Ok(Some(actual))
                        },
                        |runtime, window, actual| {
                            runtime.placement_snapshot(conn, window, actual, &bounds)
                        },
                        Instant::now,
                    )? {
                        continue;
                    }
                    if runtime.service_ground_step_with(
                        window,
                        Instant::now,
                        |window, target| window.configure_position(conn, target),
                    )? {
                        // Return to events, confirmation and host deadlines
                        // before reconsidering presentation.
                        conn.flush()?;
                        buffered_event = conn.poll_for_event_with_sequence()?;
                        continue;
                    }
                    movement_deadline = runtime
                        .ground
                        .as_ref()
                        .and_then(movement::GroundMovement::deadline);
                }
                if !owner.is_starting() {
                    runtime.developer_turn(
                        window,
                        bounds,
                        owner_busy,
                        Some(owner),
                        Some(&**presenter as &dyn direct::Presenter),
                    )?;
                    if !owner_busy && owner.active().is_some() {
                        continue;
                    }
                }
                if !owner.is_starting()
                    && (runtime.pending_pet.is_some()
                        || runtime.brain.routine.is_some()
                        || runtime.follows_hand())
                {
                    // Ground/developer work may have consumed time or buffered input.
                    if let Some(event) = conn.poll_for_event_with_sequence()? {
                        buffered_event = Some(event);
                        continue;
                    }
                    let now = Instant::now();
                    if probe_deadline(runtime, duration_deadline)
                        .into_iter()
                        .chain(remote_deadline(owner))
                        .any(|at| now >= at)
                    {
                        continue;
                    }
                    runtime.service_contact(now)?;
                    if runtime.service_pending_pet(
                        window,
                        bounds,
                        owner.active().is_some(),
                        now,
                        Some(&**presenter as &dyn direct::Presenter),
                    )? {
                        continue;
                    }
                    let (accepted, deadline) = runtime.routine_turn(
                        window,
                        bounds,
                        current_desktop,
                        owner.active().is_some(),
                        now,
                        Some(&**presenter as &dyn direct::Presenter),
                    )?;
                    if accepted {
                        continue;
                    }
                    routine_deadline = deadline;
                }
                if movement_ready && movement_deadline.is_none() {
                    if let Some(intent) = &mut runtime.intent {
                        intent.settle_arrival()?;
                    }
                    if runtime.service_directed_step_with(
                        window,
                        Instant::now,
                        |window, target| window.configure_position(conn, target),
                    )? {
                        conn.flush()?;
                        buffered_event = conn.poll_for_event_with_sequence()?;
                        continue;
                    }
                    movement_deadline = runtime
                        .intent
                        .as_mut()
                        .and_then(intentional::Intentional::deadline);
                }
                if movement_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                    continue;
                }
                runtime.refresh_frame_eligibility(now, window, owner_busy)?;
                direct_deadline = runtime.direct_service_at(window, owner_busy, now);
                if direct_deadline.is_some_and(|deadline| now >= deadline) {
                    runtime.service_admitted_direct_turn(
                        runtime_presentation::DirectTurn {
                            conn,
                            root,
                            atoms,
                            selected_monitor,
                            window,
                            owner,
                            bounds: &bounds,
                            target: *target,
                            presenter: &mut **presenter,
                        },
                        now,
                        host_deadline,
                        movement_deadline,
                        &mut direct_startup_deadline,
                        &mut buffered_event,
                    )?;
                    continue;
                }
            }
        }
        // A transition during worker-before-batch progression can already
        // have a due deadline. Give the next owner turn the CPU publication.
        #[cfg(feature = "managed-supervisor-fixture")]
        let cpu_dispatch_allowed = runtime.managed.is_none() || fallback_before_batch;
        #[cfg(not(feature = "managed-supervisor-fixture"))]
        let cpu_dispatch_allowed = true;
        // Only a drained batch, settled movement and an empty lookahead can
        // reach recurring presentation. Existing deadlines still win ties.
        if !gpu_turn
            && direct.is_none()
            && runtime.frame_tick_ready(
                Instant::now(),
                window,
                owner.active().is_some(),
                host_deadline,
            )?
            && cpu_dispatch_allowed
        {
            runtime.present_frame(
                conn,
                window,
                renderer.expect("CPU renderer"),
                presentation.as_deref_mut().expect("CPU presentation"),
                FrameKind::Scheduled,
                false,
            )?;
            if let Some(event) = conn.poll_for_event_with_sequence()? {
                buffered_event = Some(event);
                continue;
            }
        }
        #[cfg(feature = "managed-supervisor-fixture")]
        if runtime.managed.is_some() {
            if let Some((interest, deadline)) =
                managed_wait_choice(runtime, host_deadline, buffered_event.is_some())?
            {
                x11::events::wait_managed(Some(conn), &interest, deadline)?;
            }
            continue;
        }
        let presentation_deadline = if direct.is_some() {
            direct_deadline
        } else {
            runtime.frame_timing.deadline()
        };
        let timeout = host_deadline
            .into_iter()
            .chain(presentation_deadline)
            .chain(movement_deadline)
            .chain(routine_deadline)
            .chain(direct_startup_deadline)
            // Control and correction deadlines are already in host_deadline.
            .chain(
                runtime
                    .display
                    .deadline(Instant::now(), display_can_service),
            )
            .chain(
                runtime
                    .direct
                    .as_ref()
                    .filter(|d| d.prepared)
                    .and_then(|d| d.startup_sample_deadline),
            )
            .min();
        if direct.is_some() {
            buffered_event = conn.poll_for_event_with_sequence()?;
            if buffered_event.is_some() {
                continue;
            }
        }
        let (input, buffered) = runtime.developer_interest(!owner.is_starting());
        if buffered {
            continue;
        }
        if input.is_some() {
            x11::events::wait_x11_with_input(conn, timeout, input)?;
        } else {
            x11::events::wait_x11(conn, timeout)?;
        }
    })();
    if matches!(outcome, Ok(None | Some(ProbeTermination::WmClose)))
        && runtime.preferences.is_some()
        && owner.active().is_none()
        && runtime.startup.is_none()
        && runtime.body != BodyAvailability::Destroyed
        && !runtime.unplaced
    {
        if let Err(e) = (NativeVisibility {
            recover_owner: None,
            conn,
            root,
            atoms: &visibility_atoms,
            layout_atoms: atoms,
            selected_monitor,
            window,
            runtime,
            bounds: &mut bounds,
            area: &mut usable_area,
        })
        .snapshot_position(owner, None)
        {
            outcome = Err(e);
        }
    }
    runtime.startup = None;
    #[cfg(feature = "managed-supervisor-fixture")]
    if let Some(managed) = &mut runtime.managed {
        let closing = managed.begin_shutdown(Instant::now());
        outcome = outcome.and_then(|reason| closing.map(|()| reason));
    }
    if let Some(intent) = &mut runtime.intent {
        intent.close(outcome.is_err());
    }
    if let Some(ground) = &mut runtime.ground {
        ground.request_stop();
    }
    runtime.stop_frame_timing();
    if let Some(direct) = &mut runtime.direct {
        // Stopped timing has already folded its final eligible interval.
        direct.log_summary(runtime.frame_timing.settled_elapsed());
    }
    // Settle an internal Recover while its borrowed host still exists. A failed
    // shutdown ownership lookup/publication must enter the same fatal boundary,
    // rather than letting later global cleanup emit a misleading Closing reply.
    if outcome.is_ok()
        && owner
            .active()
            .is_some_and(|op| op.command == control::Command::Recover)
    {
        outcome = owner
            .closing(conn)
            .and_then(|()| owner.finish_remote(conn))
            .and(outcome);
    }
    finish_probe_run_with(outcome, |original| {
        fail_owner_operation(
            owner,
            &mut NativeVisibility {
                recover_owner: None,
                conn,
                root,
                atoms: &visibility_atoms,
                layout_atoms: atoms,
                selected_monitor,
                window,
                runtime,
                bounds: &mut bounds,
                area: &mut usable_area,
            },
            original,
        )
    })
}

/// Intentional termination retains its existing classification. Only a fatal
/// loop error invokes placement-aware teardown; every error object is moved intact.
fn finish_probe_run_with(
    outcome: Result<Option<ProbeTermination>, HostError>,
    fatal: impl FnOnce(HostError) -> HostError,
) -> Result<(), HostError> {
    match outcome {
        Ok(Some(reason)) => probe_termination_result(reason),
        Ok(None) => Ok(()),
        Err(original) => Err(fatal(original)),
    }
}

/// Exit classification shared by both control-event routing sites and normal completion.
#[derive(Clone, Copy)]
enum ProbeTermination {
    DurationExpired,
    WmClose,
    ControlEndpointLost,
}

fn probe_termination_result(reason: ProbeTermination) -> Result<(), HostError> {
    match reason {
        ProbeTermination::DurationExpired | ProbeTermination::WmClose => Ok(()),
        ProbeTermination::ControlEndpointLost => {
            same!(
                Out,
                "[LIFECYCLE] Control endpoint lost; shutting down without reacquisition"
            );
            Err(Fault::ControlLost.attach("Control endpoint lost during running probe"))
        }
    }
}

fn probe_duration_deadline(
    start: Instant,
    seconds: Option<u64>,
) -> Result<Option<Instant>, HostError> {
    seconds
        .map(|sec| {
            start
                .checked_add(Duration::from_secs(sec))
                .ok_or_else(|| "Duration exceeds supported monotonic deadline".into())
        })
        .transpose()
}

fn probe_deadline(runtime: &ProbeRuntime, duration: Option<Instant>) -> Option<Instant> {
    frame_host_state!(runtime)
        .deadline(duration)
        .into_iter()
        .chain(runtime.startup.map(|s| s.deadline))
        .min()
}

#[cfg(feature = "managed-supervisor-fixture")]
fn managed_wait_choice(
    runtime: &ProbeRuntime,
    host_deadline: Option<Instant>,
    buffered_event: bool,
) -> Result<Option<(roomie_worker_supervisor::WaitInterest, Option<Instant>)>, HostError> {
    let managed = runtime
        .managed
        .as_ref()
        .expect("managed wait requires a supervisor");
    if buffered_event || managed.immediate() {
        return Ok(None);
    }
    let (interest, retirement_deadline) = managed.interests()?;
    let deadline = host_deadline
        .into_iter()
        .chain(runtime.frame_timing.deadline())
        .chain(retirement_deadline)
        .min();
    Ok(Some((interest, deadline)))
}

fn repaint_body(
    runtime: &mut ProbeRuntime,
    renderer: Option<&Renderer>,
    conn: &impl Connection,
    window: &mut ManagedProbeWindow,
) -> Result<(), HostError> {
    if let Some(direct) = runtime.direct.as_mut() {
        direct.request_redraw(Instant::now());
    } else if let Err(error) =
        renderer
            .expect("CPU renderer")
            .paint(conn, window.window, &runtime.frames)
    {
        runtime.invalidate_frame_and_fence(conn, window);
        return Err(error);
    }
    Ok(())
}

fn restore_body_region(
    conn: &impl Connection,
    window: u32,
    region: &HitRegion,
    direct: bool,
) -> Result<u64, HostError> {
    if direct {
        let sequence = x11::shape::restore_direct_input_shape(conn, window, region)?;
        loud!(
            Out,
            "[DIRECT] Checked input coverage installed: empty={} sequence={sequence}",
            region.spans().is_empty()
        );
        Ok(sequence)
    } else {
        x11::shape::restore_body_input_shape(conn, window, region)
    }
}

fn publish_ready_if(
    body: BodyAvailability,
    publish: impl FnOnce() -> Result<(), HostError>,
) -> Result<(), HostError> {
    if body == BodyAvailability::Ready {
        publish()?;
    }
    Ok(())
}

/// Every active monitor and the outer edges of their union.
fn desktop_report(layout: &x11::monitors::DesktopLayout) -> String {
    use std::fmt::Write;
    let mut report = String::new();
    for m in &layout.monitors {
        let _ = writeln!(
            report,
            "  Active monitor:         {}x{} at +{}+{}",
            m.width, m.height, m.x, m.y
        );
    }
    let Some(topology) = layout.topology() else {
        let _ = writeln!(report, "  Outer edges:            not representable");
        return report;
    };
    for edge in topology.boundary() {
        let along = match edge.side {
            desktop::Side::Left | desktop::Side::Right => ("x", "y"),
            desktop::Side::Top | desktop::Side::Bottom => ("y", "x"),
        };
        let _ = writeln!(
            report,
            "  Outer edge {:<12} {}={}, {}={}..{}",
            format!("{:?}:", edge.side).to_lowercase(),
            along.0,
            edge.coord,
            along.1,
            edge.start,
            edge.end
        );
    }
    report
}

fn run_diagnostics(
    conn: &impl Connection,
    screen: &x11rb::protocol::xproto::Screen,
    layout: &x11::monitors::DesktopLayout,
) {
    println!("\n[X11 Session & Display]");
    println!("  Root window:            0x{:x}", screen.root);
    println!(
        "  Total screen spanning:  {}x{} px",
        screen.width_in_pixels, screen.height_in_pixels
    );
    println!("  Root visual ID:         0x{:x}", screen.root_visual);
    println!("  Root depth:             {} bpp", screen.root_depth);

    println!("\n[RandR Monitors]");
    if let Some(ref pm) = layout.primary_monitor {
        println!(
            "  Primary monitor '{}':   {}x{} at +{}+{}",
            pm.name, pm.width, pm.height, pm.x, pm.y
        );
    }
    print!("{}", desktop_report(layout));

    println!("\n[Visuals & Depths]");
    let mut depth_32_candidates = 0;
    for depth in &screen.allowed_depths {
        if depth.depth == 32 {
            for visual in &depth.visuals {
                if visual.class == VisualClass::TRUE_COLOR {
                    depth_32_candidates += 1;
                }
            }
        }
    }
    println!(
        "  Allowed depths:         {:?}",
        screen
            .allowed_depths
            .iter()
            .map(|d| d.depth)
            .collect::<Vec<_>>()
    );
    println!(
        "  32-bit TrueColor visuals: {} candidate(s) found (alpha-capable Render format verification will be performed in M01.2)",
        depth_32_candidates
    );

    println!("\n[Extensions]");
    if let Ok(cookie) = conn.render_query_version(0, 11) {
        if let Ok(reply) = cookie.reply() {
            println!(
                "  RENDER extension:       supported (v{}.{})",
                reply.major_version, reply.minor_version
            );
        }
    }
    if let Ok(cookie) = conn.shape_query_version() {
        if let Ok(reply) = cookie.reply() {
            println!(
                "  SHAPE extension:        supported (v{}.{})",
                reply.major_version, reply.minor_version
            );
        }
    }

    println!("\n[Window Manager / EWMH]");
    println!("  _NET_CURRENT_DESKTOP:    {}", layout.current_desktop);
    if let Some(wa) = layout.desktop_workarea {
        println!(
            "  Current desktop workarea: x={}, y={}, w={}, h={}",
            wa.x, wa.y, wa.width, wa.height
        );
    }
    println!(
        "  -> Usable area on main screen (desktop {}): x={}, y={}, w={}, h={}",
        layout.current_desktop,
        layout.usable_area().x,
        layout.usable_area().y,
        layout.usable_area().width,
        layout.usable_area().height
    );
}

#[cfg(test)]
#[path = "probe_tests/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "probe_tests/menu_runtime_tests.rs"]
mod menu_runtime_tests;

#[cfg(test)]
#[path = "probe_tests/layer_runtime_tests.rs"]
mod layer_runtime_tests;

#[cfg(test)]
#[path = "probe_tests/cli_tests.rs"]
mod cli_tests;

#[cfg(test)]
#[path = "probe_tests/ownership_integration_tests.rs"]
mod ownership_integration_tests;

#[cfg(test)]
#[path = "probe_tests/show_tests.rs"]
mod show_tests;

#[cfg(test)]
#[path = "probe_tests/here_service_tests.rs"]
mod here_service_tests;

#[cfg(all(test, feature = "managed-supervisor-fixture"))]
#[path = "probe_tests/managed_vulkan_tests.rs"]
mod managed_vulkan_tests;

#[cfg(test)]
#[path = "probe_tests/conformance_tests.rs"]
mod conformance_tests;

//! Static direct presentation seam for the opt-in private renderer.

use std::{
    fmt::Display,
    panic::{catch_unwind, AssertUnwindSafe},
    time::{Duration, Instant},
};

use x11rb::connection::Connection;

use crate::{
    geometry::Size,
    presentation::{ClientExtent, HitRegion, RowSpan},
    HostError,
};

/// Host-owned, checked X11 window. The presenter may borrow it for WSI until
/// shutdown and must stop using it and release its own connection there.
#[derive(Clone, Copy, Debug)]
pub struct NativeTarget<'a> {
    pub display: &'a str,
    pub screen: usize,
    pub root: u32,
    pub window: u32,
    pub depth: u8,
    pub visual: u32,
    pub extent: ClientExtent,
}

/// One sample of the fixed content on this target. Each byte is the maximum
/// composited alpha of an aligned 2×2 client-pixel block.
pub struct AlphaSample {
    pub extent: [u32; 2],
    pub stride: usize,
    pub bytes: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Present {
    Returned,
    Retry,
}

/// Invoked only by the owner. A presenter keeps its own X11 connection and
/// cannot read desktop events or issue host mutations through this interface.
pub trait Presenter {
    fn prepare(&mut self, target: NativeTarget<'_>) -> Result<(), HostError>;
    fn poll_alpha(&mut self) -> Result<Option<AlphaSample>, HostError>;
    fn present(&mut self) -> Result<Present, HostError>;
    fn shutdown(&mut self) -> Result<(), HostError>;
}

/// Run the existing desktop owner with a fixed direct presenter and one
/// explicit display selection for the host and presenter. For the initial
/// X11 envelope, both clients use a local display number and optional screen.
pub fn run(
    display: &str,
    extent: ClientExtent,
    presenter: &mut dyn Presenter,
) -> Result<(), HostError> {
    let Some(selection) = display.strip_prefix(':') else {
        return Err("Direct presentation requires a local DISPLAY such as :0.0".into());
    };
    let (display_number, screen_number) = selection.split_once('.').unwrap_or((selection, "0"));
    if !display_number.bytes().all(|digit| digit.is_ascii_digit())
        || !screen_number.bytes().all(|digit| digit.is_ascii_digit())
        || display_number.parse::<u16>().is_err()
        || screen_number.parse::<usize>().is_err()
    {
        return Err("Invalid direct-presentation DISPLAY or screen".into());
    }
    let (conn, screen_num) = x11rb::connect(Some(display))?;
    let screen = conn
        .setup()
        .roots
        .get(screen_num)
        .ok_or("Invalid X11 screen")?;
    let status = crate::run_owner(
        &conn,
        screen,
        screen_num,
        None,
        None,
        false,
        Some(Launch {
            display,
            extent,
            presenter,
        }),
        #[cfg(feature = "managed-supervisor-fixture")]
        None,
    );
    if status == crate::control::ExitCode::Success {
        Ok(())
    } else {
        Err(format!("Direct desktop owner exited with status {}", status as i32).into())
    }
}

pub(crate) struct Launch<'a> {
    pub display: &'a str,
    pub extent: ClientExtent,
    pub presenter: &'a mut dyn Presenter,
}

pub(crate) const SAMPLE_POLL: Duration = Duration::from_millis(5);
pub(crate) const SAMPLE_LIMIT: Duration = Duration::from_secs(2);
const SURFACE_RETRY: Duration = Duration::from_millis(50);

// Scope is one immutable target, pose and identity transform. The only
// sample originates before the initial map; retained coverage carries no
// wall-clock expiry. InputFence separately controls installation authority.
pub(crate) struct StaticBody {
    pub extent: ClientExtent,
    pub region: Option<HitRegion>,
    pub sample_deadline: Option<Instant>,
    pub service_at: Option<Instant>,
    pub prepared: bool,
    pub presented: bool,
    retried: bool,
}

impl StaticBody {
    pub fn new(extent: ClientExtent, now: Instant) -> Self {
        Self {
            extent,
            region: None,
            sample_deadline: Some(now + SAMPLE_LIMIT),
            service_at: Some(now),
            prepared: false,
            presented: false,
            retried: false,
        }
    }

    pub fn request_redraw(&mut self, now: Instant) {
        if self.sample_deadline.is_none() {
            self.service_at.get_or_insert(now);
        }
    }

    pub fn finish_present(&mut self, outcome: Present, now: Instant) -> Result<(), HostError> {
        match outcome {
            Present::Returned => {
                self.presented = true;
                self.retried = false;
                self.service_at = None;
                Ok(())
            }
            Present::Retry if !self.retried => {
                self.retried = true;
                self.service_at = Some(now + SURFACE_RETRY);
                Ok(())
            }
            Present::Retry => Err("Direct surface retry exhausted".into()),
        }
    }

    pub fn invalidate(&mut self) {
        self.region = None;
        self.service_at = None;
        self.sample_deadline = None;
        self.presented = false;
    }
}

pub(crate) fn alpha_region(
    extent: ClientExtent,
    sample: AlphaSample,
) -> Result<HitRegion, HostError> {
    let size = extent.size();
    let [width, height] = sample.extent.map(|edge| edge as usize);
    if width == 0
        || height == 0
        || sample.extent[0].checked_mul(2) != Some(size.width)
        || sample.extent[1].checked_mul(2) != Some(size.height)
        || sample.stride < width
        || sample.stride.checked_mul(height) != Some(sample.bytes.len())
    {
        return Err("Direct alpha sample has incompatible extent or stride".into());
    }
    // Keep the prototype's threshold, expanding both axes conservatively.
    let mut spans = Vec::new();
    for (y, row) in sample.bytes.chunks_exact(sample.stride).enumerate() {
        let mut row = row[..width].iter().enumerate().peekable();
        let mut runs = Vec::new();
        while let Some((start, &alpha)) = row.next() {
            if alpha >= 8 {
                let mut end = start + 1;
                while row.next_if(|(_, alpha)| **alpha >= 8).is_some() {
                    end += 1;
                }
                runs.push((start, end));
            }
        }
        for dy in 0..2 {
            for &(start, end) in &runs {
                spans.push(RowSpan {
                    y: i32::try_from(y * 2 + dy)?,
                    start_x: i32::try_from(start * 2)?,
                    end_x: i32::try_from(end * 2)?,
                });
            }
        }
    }
    HitRegion::new(extent, spans)
        .map_err(|error| format!("Invalid direct alpha coverage: {error:?}").into())
}

pub(crate) fn call<T>(
    phase: impl Display,
    service: impl FnOnce() -> Result<T, HostError>,
) -> Result<T, HostError> {
    match catch_unwind(AssertUnwindSafe(service)) {
        Ok(result) => result.map_err(|error| format!("Direct presenter {phase}: {error}").into()),
        Err(panic) => {
            let detail = panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("unknown panic payload");
            Err(format!("Direct presenter {phase} panicked: {detail}").into())
        }
    }
}

// Validate the client canvas before native setup. This also bounds the alpha
// conversion and X11 coordinate range independently of presenter output.
pub(crate) fn validate_extent(extent: ClientExtent) -> Result<(), HostError> {
    let Size { width, height } = extent.size();
    if width > 1024 || height > 1024 || width % 2 != 0 || height % 2 != 0 {
        return Err("Unsupported direct fixed canvas".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        control, geometry, tests::test_window, BodyAvailability, InputPlacement, ProbeRuntime,
    };
    use x11rb::protocol::xproto::{MapNotifyEvent, MAP_NOTIFY_EVENT};

    fn extent() -> ClientExtent {
        ClientExtent::new(Size::new(4, 4)).unwrap()
    }

    fn sample(bytes: [u8; 4]) -> AlphaSample {
        AlphaSample {
            extent: [2, 2],
            stride: 2,
            bytes: bytes.to_vec(),
        }
    }

    #[test]
    fn fixed_alpha_uses_checked_stride_half_open_coverage_and_real_empty_sample() {
        let coverage = alpha_region(extent(), sample([8, 7, 0, 255])).unwrap();
        for x in 0..4 {
            for y in 0..4 {
                assert_eq!(
                    coverage.contains(geometry::Point::new(x, y)),
                    x / 2 == y / 2
                );
            }
        }
        assert!(alpha_region(extent(), sample([0; 4]))
            .unwrap()
            .spans()
            .is_empty());
        assert!(alpha_region(
            extent(),
            AlphaSample {
                stride: 1,
                ..sample([0; 4])
            }
        )
        .is_err());
        assert!(alpha_region(
            extent(),
            AlphaSample {
                extent: [1, 2],
                ..sample([0; 4])
            }
        )
        .is_err());
    }

    #[test]
    fn direct_startup_requires_returned_present_and_genuine_checked_empty_coverage() {
        for bytes in [[0; 4], [255; 4]] {
            let now = Instant::now();
            let window = test_window();
            let mut runtime =
                ProbeRuntime::with_presentation(extent(), crate::FrameTiming::new(None));
            runtime.direct = Some(StaticBody::new(extent(), now));
            runtime.arm_map_input_sync(9);
            runtime.body = BodyAvailability::Ready;
            assert!(!runtime.direct_startup_ready(&window));
            runtime.direct.as_mut().unwrap().region =
                Some(alpha_region(extent(), sample(bytes)).unwrap());
            let map = MapNotifyEvent {
                response_type: MAP_NOTIFY_EVENT,
                sequence: 9,
                window: window.window,
                event: window.window,
                override_redirect: false,
            };
            let synthetic = MapNotifyEvent {
                response_type: MAP_NOTIFY_EVENT | 0x80,
                ..map
            };
            runtime
                .synchronize_placed_map_input_with(&synthetic, &window, 9, |_| {
                    panic!("synthetic map cannot enable input")
                })
                .unwrap();
            assert!(!runtime.body_input_ready());
            runtime
                .synchronize_placed_map_input_with(&map, &window, 9, |region| {
                    assert_eq!(region.spans().is_empty(), bytes == [0; 4]);
                    Ok(10)
                })
                .unwrap();
            assert!(runtime.body_input_ready());
            assert!(!runtime.direct_startup_ready(&window));
            let direct = runtime.direct.as_mut().unwrap();
            direct.finish_present(Present::Retry, now).unwrap();
            assert!(!runtime.direct_startup_ready(&window));
            runtime
                .direct
                .as_mut()
                .unwrap()
                .finish_present(Present::Returned, now)
                .unwrap();
            assert!(runtime.direct_startup_ready(&window));
            assert!(runtime.frames.committed().is_none());
        }
    }

    #[test]
    fn visibility_restore_reuses_frozen_coverage_without_presenter_service() {
        let now = Instant::now();
        let mut window = test_window();
        let mut runtime = ProbeRuntime::with_presentation(extent(), crate::FrameTiming::new(None));
        let mut direct = StaticBody::new(extent(), now - Duration::from_secs(3600));
        direct.sample_deadline = None;
        direct.region = Some(alpha_region(extent(), sample([0; 4])).unwrap());
        direct.finish_present(Present::Returned, now).unwrap();
        runtime.direct = Some(direct);
        runtime
            .fence_visibility_input_with(&mut window, || Ok(11), |_, _| Ok(()), |_| Ok(()))
            .unwrap();
        let geometry = geometry::Rect::new(window.x(), window.y(), 4, 4);
        let placement = InputPlacement {
            selected_monitor: 4,
            observed_monitor: 4,
            geometry,
            bounds: crate::checked_probe_bounds(geometry, extent().size()).unwrap(),
        };
        let evidence = control::VisibilityEvidence {
            destroyed: false,
            wm_state: control::WmState::Normal,
            map_state: control::Evidence::Readable(control::MapState::Viewable),
            hidden: control::Evidence::Readable(false),
            workspace: control::Workspace::Current,
            capability: control::Capability::Supported,
            coherent: true,
        };
        runtime.body = BodyAvailability::Ready;
        runtime
            .restore_visibility_input_with(&window, evidence, &placement, |region| {
                assert!(region.spans().is_empty());
                Ok(12)
            })
            .unwrap();
        assert!(runtime.body_input_ready());
        assert!(runtime.direct_service_at(&window, false).is_some());
        assert!(runtime.direct_service_at(&window, true).is_none());
        runtime.pending_move = Some(geometry.origin());
        assert!(runtime.direct_service_at(&window, false).is_none());
    }

    #[test]
    fn terminal_retry_and_recoverable_unwind_are_reported() {
        let now = Instant::now();
        let mut state = StaticBody::new(extent(), now);
        state.sample_deadline = None;
        state.finish_present(Present::Retry, now).unwrap();
        state.request_redraw(now);
        assert_eq!(state.service_at, Some(now + SURFACE_RETRY));
        assert!(state
            .finish_present(Present::Retry, now + SURFACE_RETRY)
            .is_err());
        let failure = call::<()>("fixture", || panic!("native unwind"));
        assert!(failure.unwrap_err().to_string().contains("native unwind"));
    }
}

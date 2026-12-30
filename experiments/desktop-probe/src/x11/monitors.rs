use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::randr::{
    Connection as OutputConnection, ConnectionExt as RandrExt, ModeFlag, ModeInfo, NotifyMask,
    SetConfig,
};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as XprotoExt, EventMask,
    GetPropertyReply, Window,
};

pub mod destination;

use crate::desktop::{DesktopTopology, SingleMonitor};
use crate::diagnostics::{Fault, Kept};
pub use crate::geometry::Rect;
use crate::geometry::Size;
type HostError = Box<dyn std::error::Error>;

#[derive(Debug, Clone)]
pub struct MonitorGeometry {
    pub name: String,
    pub name_atom: Atom,
    pub outputs: Vec<u32>,
    pub is_primary: bool,
    pub x: i16,
    pub y: i16,
    pub width: u16,
    pub height: u16,
}

#[derive(Debug)]
pub(crate) struct LayoutPending(pub String);
impl std::fmt::Display for LayoutPending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for LayoutPending {}
pub struct DesktopLayout {
    /// Where she may be on it for now.
    pub(crate) policy: SingleMonitor,
    /// Every active monitor as reported, empty ones included, ordered as in
    /// `ThrowLayout`. A flight ends when this list changes.
    pub(crate) monitors: Vec<Rect>,
    // Kept for the diagnostic display; refresh selects by name_atom, never by primary status.
    pub primary_monitor: Option<MonitorGeometry>,
    pub current_desktop: u32,
    pub desktop_workarea: Option<Rect>,
}

impl DesktopLayout {
    /// The part of the retained monitor she may rest on.
    pub(crate) fn usable_area(&self) -> Rect {
        self.policy.usable()
    }

    /// Built on demand, so that monitors it cannot represent stop nothing.
    pub(crate) fn topology(&self) -> Option<DesktopTopology> {
        DesktopTopology::new(self.monitors.iter().copied())
    }
}

pub struct LayoutAtoms {
    pub workarea: Atom,
    pub current_desktop: Atom,
    pub wm_desktop: Atom,
    pub number_of_desktops: Atom,
    pub desktop_viewport: Atom,
}
impl LayoutAtoms {
    pub fn subscribe(conn: &impl Connection, root: Window) -> Result<Self, HostError> {
        let version = conn.randr_query_version(1, 5)?.reply()?;
        if (version.major_version, version.minor_version) < (1, 5) {
            return Err("RandR 1.5 monitor identities are required".into());
        }
        conn.randr_select_input(
            root,
            NotifyMask::SCREEN_CHANGE
                | NotifyMask::CRTC_CHANGE
                | NotifyMask::OUTPUT_CHANGE
                | NotifyMask::OUTPUT_PROPERTY
                | NotifyMask::RESOURCE_CHANGE,
        )?
        .check()?;
        conn.change_window_attributes(
            root,
            &ChangeWindowAttributesAux::new()
                .event_mask(EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY),
        )?
        .check()?;
        Ok(Self {
            workarea: conn.intern_atom(false, b"_NET_WORKAREA")?.reply()?.atom,
            current_desktop: conn
                .intern_atom(false, b"_NET_CURRENT_DESKTOP")?
                .reply()?
                .atom,
            wm_desktop: conn.intern_atom(false, b"_NET_WM_DESKTOP")?.reply()?.atom,
            number_of_desktops: conn
                .intern_atom(false, b"_NET_NUMBER_OF_DESKTOPS")?
                .reply()?
                .atom,
            desktop_viewport: conn
                .intern_atom(false, b"_NET_DESKTOP_VIEWPORT")?
                .reply()?
                .atom,
        })
    }
}

pub fn query_desktop_layout(
    conn: &impl Connection,
    root: Window,
    atoms: &LayoutAtoms,
    selected: Option<Atom>,
) -> Result<DesktopLayout, HostError> {
    query_layout(conn, root, atoms, selected, false)
}

/// Control/readiness must never use the diagnostic desktop-zero fallback.
pub fn query_control_layout(
    conn: &impl Connection,
    root: Window,
    atoms: &LayoutAtoms,
    selected: Atom,
) -> Result<DesktopLayout, HostError> {
    query_layout(conn, root, atoms, Some(selected), true)
}

fn query_layout(
    conn: &impl Connection,
    root: Window,
    atoms: &LayoutAtoms,
    selected: Option<Atom>,
    strict: bool,
) -> Result<DesktopLayout, HostError> {
    let monitors =
        query_monitors(conn, root).map_err(|e| format!("RandR monitor query failed: {e}"))?;
    let monitor = select_monitor(&monitors, selected)?;
    let current_desktop = parse_current_desktop(
        &conn
            .get_property(false, root, atoms.current_desktop, AtomEnum::ANY, 0, 1)?
            .reply()?,
        strict,
    )?;
    let property = conn
        .get_property(false, root, atoms.workarea, AtomEnum::ANY, 0, 65536)?
        .reply()?;
    let desktop_workarea = parse_workarea(&property, current_desktop)?;
    if desktop_workarea.is_none() {
        same!(
            Err,
            "[WARN] _NET_WORKAREA absent; using selected-monitor bounds"
        );
    }
    let usable_area = intersect_workarea(&monitor, desktop_workarea)?;
    let named = monitors.iter().map(|m| {
        let rect = Rect::new(m.x.into(), m.y.into(), m.width.into(), m.height.into());
        (m.name_atom, rect)
    });
    Ok(DesktopLayout {
        policy: SingleMonitor::new(usable_area, named, monitor.name_atom),
        monitors: ordered(monitors.iter().map(|m| (m.x, m.y, m.width, m.height))),
        primary_monitor: Some(monitor),
        current_desktop,
        desktop_workarea,
    })
}

// Legacy diagnostic/control policy is deliberately independent of destination validation.
fn parse_current_desktop(property: &GetPropertyReply, strict: bool) -> Result<u32, HostError> {
    match cardinal_values(property)? {
        None if !strict => {
            same!(Err, "[WARN] _NET_CURRENT_DESKTOP absent; using desktop 0");
            Ok(0)
        }
        None => Err(LayoutPending("Malformed _NET_CURRENT_DESKTOP".into()).into()),
        Some(values) if values.len() == 1 && values[0] != u32::MAX => Ok(values[0]),
        _ => Err("Malformed _NET_CURRENT_DESKTOP".into()),
    }
}

fn select_monitor(
    monitors: &[MonitorGeometry],
    selected: Option<Atom>,
) -> Result<MonitorGeometry, HostError> {
    if let Some(atom) = selected {
        monitors.iter().find(|m| m.name_atom == atom).cloned().ok_or_else(|| LayoutPending(format!("Selected monitor atom 0x{atom:x} disappeared; automatic migration is unsupported")).into())
    } else {
        monitors
            .iter()
            .find(|m| m.is_primary)
            .or_else(|| monitors.first())
            .cloned()
            .ok_or_else(|| {
                LayoutPending("RandR returned no active monitors; placement unsupported".into())
                    .into()
            })
    }
}

pub(crate) fn retained_refresh(
    conn: &impl Connection,
    root: Window,
    selected: Atom,
) -> Result<f64, HostError> {
    let monitor = select_monitor(&query_monitors(conn, root)?, Some(selected))?;
    monitor_refresh(conn, root, &monitor)
}

pub(crate) fn monitor_refresh(
    conn: &impl Connection,
    root: Window,
    monitor: &MonitorGeometry,
) -> Result<f64, HostError> {
    let resources = available_mode_reply(conn.randr_get_screen_resources_current(root)?.reply())?;
    let mut rates = Vec::new();
    if let Some(resources) = resources {
        for &output in &monitor.outputs {
            if !resources.outputs.contains(&output) {
                continue;
            }
            let info = available_mode_reply(
                conn.randr_get_output_info(output, resources.config_timestamp)?
                    .reply(),
            )?;
            let Some(info) = info.filter(|info| {
                info.status == SetConfig::SUCCESS
                    && info.connection == OutputConnection::CONNECTED
                    && resources.crtcs.contains(&info.crtc)
            }) else {
                continue;
            };
            let crtc = available_mode_reply(
                conn.randr_get_crtc_info(info.crtc, resources.config_timestamp)?
                    .reply(),
            )?;
            if let Some(crtc) = crtc.filter(|crtc| {
                crtc.status == SetConfig::SUCCESS
                    && crtc.mode != 0
                    && crtc.outputs.contains(&output)
            }) {
                rates.extend(
                    resources
                        .modes
                        .iter()
                        .filter(|mode| mode.id == crtc.mode)
                        .filter_map(mode_rate),
                );
            }
        }
    }
    let (rate, fallback, conflicting) = refresh_choice(&rates);
    if fallback || conflicting {
        same!(
            Err,
            "[DIRECT] Retained monitor 0x{:x} rate={rate:.6} Hz fallback={fallback} active_output_rates={rates:?}",
            monitor.name_atom,
        );
    }
    Ok(rate)
}

fn available_mode_reply<T>(reply: Result<T, ReplyError>) -> Result<Option<T>, HostError> {
    match reply {
        Ok(reply) => Ok(Some(reply)),
        Err(ReplyError::X11Error(error)) => {
            kept!(
                Err,
                Kept::Failed("[DIRECT] RandR mode data unavailable", Fault::X11Io),
                "[DIRECT] RandR mode data unavailable: {error:?}"
            );
            Ok(None)
        }
        Err(error) => Err(error.into()),
    }
}

fn mode_rate(mode: &ModeInfo) -> Option<f64> {
    let total = u64::from(mode.htotal).checked_mul(u64::from(mode.vtotal))?;
    if total == 0 || mode.dot_clock == 0 {
        return None;
    }
    let multiplier = if mode.mode_flags.contains(ModeFlag::INTERLACE) {
        2.0
    } else {
        1.0
    };
    let divisor = if mode.mode_flags.contains(ModeFlag::DOUBLE_SCAN) {
        2.0
    } else {
        1.0
    };
    Some(f64::from(mode.dot_clock) * multiplier / (total as f64 * divisor))
}

fn refresh_choice(rates: &[f64]) -> (f64, bool, bool) {
    let rate = rates.iter().copied().min_by(f64::total_cmp);
    (
        rate.unwrap_or(60.0),
        rate.is_none(),
        rate.is_some_and(|min| rates.iter().any(|rate| (rate - min).abs() > 0.000_001)),
    )
}

fn intersect_workarea(
    monitor: &MonitorGeometry,
    workarea: Option<Rect>,
) -> Result<Rect, HostError> {
    let bounds = Rect::new(
        monitor.x.into(),
        monitor.y.into(),
        monitor.width.into(),
        monitor.height.into(),
    );
    let Some(area) = workarea else {
        return Ok(bounds);
    };
    let x = bounds.x.max(area.x);
    let y = bounds.y.max(area.y);
    let right = bounds.right()?.min(area.right()?);
    let bottom = bounds.bottom()?.min(area.bottom()?);
    if right <= x || bottom <= y {
        return Err(LayoutPending(
            "Selected monitor and workarea have an empty intersection".into(),
        )
        .into());
    }
    Ok(Rect::new(x, y, (right - x) as u32, (bottom - y) as u32))
}

pub fn cardinal_values(property: &GetPropertyReply) -> Result<Option<Vec<u32>>, HostError> {
    if property.type_ == x11rb::NONE {
        return if property.format == 0
            && property.length == 0
            && property.value_len == 0
            && property.bytes_after == 0
            && property.value.is_empty()
        {
            Ok(None)
        } else {
            Err("Malformed absent CARDINAL property".into())
        };
    }
    if property.type_ != AtomEnum::CARDINAL.into()
        || property.format != 32
        || property.bytes_after != 0
        || property.length != property.value_len
        || usize::try_from(property.value_len)
            .ok()
            .and_then(|n| n.checked_mul(4))
            != Some(property.value.len())
    {
        return Err("Malformed or truncated CARDINAL property".into());
    }
    Ok(Some(
        property
            .value32()
            .ok_or("Invalid CARDINAL payload")?
            .collect(),
    ))
}

fn parse_workarea(property: &GetPropertyReply, desktop: u32) -> Result<Option<Rect>, HostError> {
    let Some(values) = cardinal_values(property)? else {
        return Ok(None);
    };
    let offset = usize::try_from(desktop)?
        .checked_mul(4)
        .ok_or("Workarea index overflow")?;
    if values.len() % 4 == 0 && offset.checked_add(4).is_some_and(|end| end > values.len()) {
        return Err(LayoutPending(
            "Malformed _NET_WORKAREA or missing current desktop entry".into(),
        )
        .into());
    }
    if values.len() % 4 != 0 {
        return Err("Malformed _NET_WORKAREA or missing current desktop entry".into());
    }
    let rect = Rect::new(
        values[offset] as i32,
        values[offset + 1] as i32,
        values[offset + 2],
        values[offset + 3],
    );
    if rect.width == 0 || rect.height == 0 {
        return Err(LayoutPending("Empty _NET_WORKAREA".into()).into());
    }
    rect.right()?;
    rect.bottom()?;
    Ok(Some(rect))
}

pub fn query_monitors(
    conn: &impl Connection,
    root: Window,
) -> Result<Vec<MonitorGeometry>, HostError> {
    let reply = conn.randr_get_monitors(root, true)?.reply()?;
    Ok(reply
        .monitors
        .into_iter()
        .map(|mon| {
            let name = conn
                .get_atom_name(mon.name)
                .ok()
                .and_then(|cookie| cookie.reply().ok())
                .map(|reply| String::from_utf8_lossy(&reply.name).into_owned())
                .unwrap_or_else(|| format!("0x{:x}", mon.name));
            MonitorGeometry {
                name,
                name_atom: mon.name,
                outputs: mon.outputs,
                is_primary: mon.primary,
                x: mon.x,
                y: mon.y,
                width: mon.width,
                height: mon.height,
            }
        })
        .collect())
}

fn ordered(monitors: impl Iterator<Item = (i16, i16, u16, u16)>) -> Vec<Rect> {
    let mut monitors: Vec<_> = monitors
        .map(|(x, y, w, h)| Rect::new(x.into(), y.into(), w.into(), h.into()))
        .collect();
    monitors.sort_by_key(|r| (r.x, r.y, r.width, r.height));
    monitors
}

/// The root extent and active monitors of one instant, only where the monitors
/// fill the root exactly. There the pointer can stop at nothing but the outer
/// desktop edge, which is what the release estimator assumes (OI-038).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ThrowLayout {
    root: Size,
    monitors: Vec<Rect>,
}

impl ThrowLayout {
    /// `None` for gaps, overlaps (so also mirrored outputs), monitors past the
    /// root, empty sizes and anything that overflows.
    pub(crate) fn new(root: Size, monitors: Vec<Rect>) -> Option<Self> {
        let area = |w: u32, h: u32| u64::from(w).checked_mul(h.into()).filter(|&a| a > 0);
        let (width, height) = (
            i32::try_from(root.width).ok()?,
            i32::try_from(root.height).ok()?,
        );
        let mut covered = 0u64;
        for (i, m) in monitors.iter().enumerate() {
            let (right, bottom) = (m.checked_right()?, m.checked_bottom()?);
            if m.x < 0 || m.y < 0 || right > width || bottom > height {
                return None;
            }
            for other in &monitors[..i] {
                if m.x < other.checked_right()?
                    && other.x < right
                    && m.y < other.checked_bottom()?
                    && other.y < bottom
                {
                    return None;
                }
            }
            covered = covered.checked_add(area(m.width, m.height)?)?;
        }
        (covered == area(root.width, root.height)?).then_some(Self { root, monitors })
    }

    pub(crate) fn root(&self) -> Size {
        self.root
    }

    pub(crate) fn monitors(&self) -> &[Rect] {
        &self.monitors
    }
}

/// `None` where the server answers with an error. A lost connection is fatal.
fn answered<T>(reply: Result<T, ReplyError>) -> Result<Option<T>, HostError> {
    match reply {
        Ok(reply) => Ok(Some(reply)),
        Err(ReplyError::X11Error(error)) => {
            loud!(Err, "[Flight] layout unavailable: {error:?}");
            Ok(None)
        }
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn query_root_size(
    conn: &impl Connection,
    root: Window,
) -> Result<Option<Size>, HostError> {
    let reply = answered(conn.get_geometry(root)?.reply())?;
    Ok(reply.map(|r| Size::new(r.width.into(), r.height.into())))
}

/// Both facts in one exchange, or `None` where throwing is unsupported.
pub(crate) fn query_throw_layout(
    conn: &impl Connection,
    root: Window,
) -> Result<Option<ThrowLayout>, HostError> {
    let geometry = conn.get_geometry(root)?;
    let monitors = conn.randr_get_monitors(root, true)?;
    // Read both replies first: the error of a dropped one would arrive as an
    // event, which is fatal.
    let (geometry, monitors) = (geometry.reply(), monitors.reply());
    let (geometry, monitors) = (answered(geometry)?, answered(monitors)?);
    Ok(geometry.zip(monitors).and_then(|(g, m)| {
        let monitors = m.monitors.iter().map(|m| (m.x, m.y, m.width, m.height));
        ThrowLayout::new(
            Size::new(g.width.into(), g.height.into()),
            ordered(monitors),
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_reply_is_no_layout_and_a_lost_connection_is_fatal() {
        let error = x11rb::x11_utils::X11Error {
            error_kind: x11rb::protocol::ErrorKind::Drawable,
            error_code: 9,
            sequence: 1,
            bad_value: 0,
            minor_opcode: 0,
            major_opcode: 14,
            extension_name: None,
            request_name: None,
        };
        assert_eq!(answered(Ok(1)).unwrap(), Some(1));
        assert_eq!(
            answered::<()>(Err(ReplyError::X11Error(error))).unwrap(),
            None
        );
        let lost = x11rb::errors::ConnectionError::UnknownError;
        assert!(answered::<()>(Err(lost.into())).is_err());
    }

    fn monitor(atom: u32, primary: bool) -> MonitorGeometry {
        MonitorGeometry {
            name: format!("{atom}"),
            name_atom: atom,
            outputs: vec![atom + 10],
            is_primary: primary,
            x: -1920,
            y: 0,
            width: 1920,
            height: 1080,
        }
    }
    fn property(values: &[u32]) -> GetPropertyReply {
        GetPropertyReply {
            format: 32,
            sequence: 0,
            length: values.len() as u32,
            type_: AtomEnum::CARDINAL.into(),
            bytes_after: 0,
            value_len: values.len() as u32,
            value: values.iter().flat_map(|v| v.to_ne_bytes()).collect(),
        }
    }
    #[test]
    fn active_mode_math_preserves_fractions_and_selects_lowest_valid_rate() {
        let mut mode = ModeInfo {
            dot_clock: 148_351_500,
            htotal: 2200,
            vtotal: 1125,
            ..Default::default()
        };
        let normal = mode_rate(&mode).unwrap();
        assert!((normal - 59.94).abs() < 0.000_001);
        mode.mode_flags = ModeFlag::INTERLACE;
        assert_eq!(mode_rate(&mode), Some(normal * 2.0));
        mode.mode_flags = ModeFlag::DOUBLE_SCAN;
        assert_eq!(mode_rate(&mode), Some(normal / 2.0));
        mode.mode_flags = ModeFlag::DOUBLE_SCAN | ModeFlag::INTERLACE;
        assert_eq!(mode_rate(&mode), Some(normal));
        mode.vtotal = 0;
        assert!(mode_rate(&mode).is_none());
        mode.vtotal = 1125;
        mode.dot_clock = 0;
        assert!(mode_rate(&mode).is_none());
        assert_eq!(
            refresh_choice(&[144.0, normal, 60.0]),
            (normal, false, true)
        );
        assert_eq!(refresh_choice(&[normal, normal]), (normal, false, false));
        assert_eq!(refresh_choice(&[]), (60.0, true, false));
    }

    #[test]
    fn primary_change_preserves_identity_and_removal_is_an_error() {
        let monitors = vec![monitor(1, false), monitor(2, true)];
        assert_eq!(select_monitor(&monitors, Some(1)).unwrap().name_atom, 1);
        assert!(select_monitor(&monitors[1..], Some(1))
            .unwrap_err()
            .to_string()
            .contains("disappeared"));
    }
    #[test]
    fn absent_and_malformed_workarea_are_distinct() {
        let mut absent = property(&[]);
        absent.type_ = 0;
        absent.format = 0;
        assert_eq!(parse_workarea(&absent, 0).unwrap(), None);
        assert!(parse_workarea(&property(&[]), 0).is_err());
        assert!(parse_workarea(&property(&[0, 0, 100, 100]), 1).is_err());
        assert!(parse_workarea(&property(&[0, 0, 0, 100]), 0).is_err());
        let mut truncated = property(&[0, 0, 100, 100]);
        truncated.bytes_after = 4;
        assert!(parse_workarea(&truncated, 0).is_err());
        truncated.bytes_after = 0;
        truncated.type_ = AtomEnum::STRING.into();
        assert!(parse_workarea(&truncated, 0).is_err());
    }

    #[test]
    fn control_layout_cardinal_lengths_and_absent_encoding_are_strict() {
        let valid = property(&[0, 0, 100, 100]);
        for case in 0..5 {
            let mut reply = valid.clone();
            match case {
                0 => reply.length += 1,
                1 => reply.value_len += 1,
                2 => {
                    reply.value.pop();
                }
                3 => reply.bytes_after = 4,
                _ => reply.type_ = x11rb::NONE,
            }
            assert!(cardinal_values(&reply).is_err());
        }
    }
    #[test]
    fn diagnostic_desktop_zero_fallback_and_strict_control_policy_remain_separate() {
        let mut absent = property(&[]);
        absent.type_ = x11rb::NONE;
        absent.format = 0;
        assert_eq!(parse_current_desktop(&absent, false).unwrap(), 0);
        assert!(parse_current_desktop(&absent, true).is_err());
        for strict in [false, true] {
            // Neither legacy path requires a desktop-count property.
            assert_eq!(parse_current_desktop(&property(&[12]), strict).unwrap(), 12);
            for p in [property(&[]), property(&[1, 2]), property(&[u32::MAX])] {
                assert!(parse_current_desktop(&p, strict).is_err());
            }
            let mut malformed = absent.clone();
            malformed.bytes_after = 4;
            assert!(parse_current_desktop(&malformed, strict).is_err());
        }
    }

    #[test]
    fn legacy_workarea_still_selects_current_entry_without_destination_count_policy() {
        let p = property(&[0, 0, 100, 100, 10, 20, 800, 600, 30, 40, 900, 700]);
        assert_eq!(
            parse_workarea(&p, 1).unwrap(),
            Some(Rect::new(10, 20, 800, 600))
        );
        assert_eq!(
            parse_workarea(&p, 2).unwrap(),
            Some(Rect::new(30, 40, 900, 700))
        );
        assert!(parse_workarea(&p, 3).is_err());
    }

    #[test]
    fn only_settling_selection_and_usable_area_can_be_deferred_on_wake() {
        use crate::availability::transient;
        let retained = monitor(2, false);
        for list in [vec![], vec![monitor(9, true)]] {
            let lost = select_monitor(&list, Some(2)).unwrap_err();
            assert!(transient(&lost));
            assert!(lost
                .to_string()
                .contains("Selected monitor atom 0x2 disappeared"));
        }
        let found = select_monitor(&[monitor(9, true), retained], Some(2)).unwrap();
        assert_eq!(found.name_atom, 2);
        assert!(transient(
            &parse_workarea(&property(&[0, 0, 0, 0]), 0).unwrap_err()
        ));
        assert!(transient(
            &parse_workarea(&property(&[0, 0, 100, 100]), 1).unwrap_err()
        ));
        assert!(!transient(
            &parse_workarea(&property(&[0, 1, 2]), 0).unwrap_err()
        ));
        assert!(transient(
            &intersect_workarea(&found, Some(Rect::new(0, 0, 400, 400))).unwrap_err()
        ));
        assert!(!transient(
            &intersect_workarea(&found, Some(Rect::new(i32::MAX, 0, 400, 400))).unwrap_err()
        ));
        let valid = Rect::new(-400, 0, 400, 400);
        assert_eq!(intersect_workarea(&found, Some(valid)).unwrap(), valid);
    }

    #[test]
    fn intersections_are_checked_and_never_expand_empty_or_invalid_fit() {
        let monitor = monitor(1, true);
        assert!(intersect_workarea(&monitor, Some(Rect::new(0, 0, 100, 100))).is_err());
        assert!(intersect_workarea(&monitor, Some(Rect::new(i32::MAX, 0, u32::MAX, 100))).is_err());
        let small = intersect_workarea(&monitor, Some(Rect::new(-100, 0, 100, 100))).unwrap();
        assert!(crate::geometry::compute_valid_origin_bounds(
            small,
            crate::geometry::Size::new(160, 160)
        )
        .is_err());
        assert_eq!(
            intersect_workarea(&monitor, Some(Rect::new(-1900, 48, 1900, 1032))).unwrap(),
            Rect::new(-1900, 48, 1900, 1032)
        );
    }
}

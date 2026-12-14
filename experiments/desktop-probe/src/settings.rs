//! Opt-in daily preferences. Only the owner writes. Launch-specific numeric
//! validation stays with the direct launcher's existing getters.

use crate::{
    control::{Command, Origin, Status},
    geometry::{Point, Rect, Size},
    x11::monitors::DesktopLayout,
};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

pub(crate) fn desktop(v: &str) -> Option<u32> {
    if !v.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    v.parse::<u32>().ok()?.checked_sub(1)
}

const LIMIT: u64 = 8192;
const KEYS: [(&str, &str); 9] = [
    ("canvas_size", "380"),
    ("movement_mode", "plane"),
    ("gravity", "1200"),
    ("movement_hz", "60"),
    ("walk_multiplier", "1"),
    ("pace", "balanced"),
    ("minimum_fps", ""),
    ("maximum_fps", ""),
    ("mask_cap", "60"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Position {
    point: Point,
    edge: u32,
    desktop: u32,
    count: u32,
    name: String,
    monitor: Rect,
    area: Rect,
}
impl Position {
    fn valid(&self) -> bool {
        let n = self.edge;
        !self.name.is_empty()
            && self.name.len() <= 256
            && !self.name.starts_with("0x")
            && self
                .name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c))
            && n > 0
            && n <= 1024
            && n.is_multiple_of(2)
            && self.desktop < self.count
            && self.monitor.x <= self.area.x
            && self.monitor.y <= self.area.y
            && self
                .monitor
                .checked_right()
                .zip(self.area.checked_right())
                .is_some_and(|(m, a)| a <= m)
            && self
                .monitor
                .checked_bottom()
                .zip(self.area.checked_bottom())
                .is_some_and(|(m, a)| a <= m)
            && crate::checked_probe_bounds(self.area, Size::new(n, n))
                .is_ok_and(|b| b.contains(self.point))
    }
    pub fn new(layout: &DesktopLayout, count: u32, point: Point, edge: u32) -> Option<Self> {
        let m = layout.primary_monitor.as_ref()?;
        let p = Self {
            point,
            edge,
            count,
            desktop: layout.current_desktop,
            name: m.name.clone(),
            area: layout.usable_area,
            monitor: Rect::new(m.x.into(), m.y.into(), m.width.into(), m.height.into()),
        };
        p.valid().then_some(p)
    }
    fn parse(v: &str) -> Option<Self> {
        let mut fields = v.split(',');
        let name = fields.next()?.to_owned();
        let point = Point::new(fields.next()?.parse().ok()?, fields.next()?.parse().ok()?);
        let edge = fields.next()?.parse().ok()?;
        let desktop = fields.next()?.parse().ok()?;
        let count = fields.next()?.parse().ok()?;
        let mut rect = || {
            Some(Rect::new(
                fields.next()?.parse().ok()?,
                fields.next()?.parse().ok()?,
                fields.next()?.parse().ok()?,
                fields.next()?.parse().ok()?,
            ))
        };
        let p = Self {
            name,
            point,
            edge,
            desktop,
            count,
            monitor: rect()?,
            area: rect()?,
        };
        (fields.next().is_none() && p.valid()).then_some(p)
    }
    fn encode(&self) -> String {
        let m = self.monitor;
        let a = self.area;
        format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            self.name,
            self.point.x,
            self.point.y,
            self.edge,
            self.desktop,
            self.count,
            m.x,
            m.y,
            m.width,
            m.height,
            a.x,
            a.y,
            a.width,
            a.height
        )
    }
}

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Ok(m) if m.is_file() && m.len() <= LIMIT => (),
        Err(e) => return Err(e),
        _ => {
            return Err(io::Error::other(
                "expected a regular settings file up to 8192 bytes",
            ))
        }
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() > LIMIT as usize {
        return Err(io::Error::other("oversize settings"));
    }
    Ok(Some(bytes))
}
fn parse(bytes: &[u8]) -> Option<BTreeMap<String, String>> {
    let mut map = BTreeMap::new();
    for line in std::str::from_utf8(bytes).ok()?.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (k, v) = line.split_once('=')?;
        let k = k.trim();
        if !matches!(
            k,
            "version" | "workspace" | "layer_policy" | "origin" | "autonomy"
        ) && !KEYS.iter().any(|(key, _)| *key == k)
        {
            return None;
        }
        if map.insert(k.to_owned(), v.trim().to_owned()).is_some() {
            return None;
        }
    }
    (map.get("version")? == "1").then_some(map)
}

pub struct Preferences {
    path: PathBuf,
    expected: Option<Vec<u8>>,
    pub(crate) writable: bool,
    canonical_daily: bool,
    valid: bool,
    values: BTreeMap<String, String>,
    pub(crate) forced: Option<Command>,
    pub(crate) workspace: Option<u32>,
    position: Option<Position>,
    dirty: bool,
}
impl Preferences {
    pub fn load(path: PathBuf, canonical_daily: bool) -> Self {
        let mut prefs = Self {
            path,
            expected: None,
            writable: canonical_daily,
            canonical_daily,
            valid: true,
            values: BTreeMap::new(),
            forced: Some(Command::LayerAbove),
            workspace: None,
            position: None,
            dirty: false,
        };
        match read(&prefs.path) {
            Ok(None) => return prefs,
            Ok(Some(bytes)) => {
                let Some(map) = parse(&bytes) else {
                    prefs.invalid("structure or version");
                    return prefs;
                };
                prefs.expected = Some(bytes);
                prefs.values = map;
            }
            Err(e) => {
                prefs.invalid(&e.to_string());
                return prefs;
            }
        }
        if prefs
            .values
            .get("autonomy")
            .is_some_and(|v| v != "on" && v != "off")
        {
            prefs.invalid("autonomy");
        }
        match prefs.values.get("layer_policy").map(String::as_str) {
            None | Some("force-above") => (),
            Some("force-normal") => prefs.forced = Some(Command::LayerNormal),
            Some("force-below") => prefs.forced = Some(Command::LayerBelow),
            Some("character") => prefs.forced = None,
            _ => prefs.invalid("layer_policy"),
        }
        if let Some(v) = prefs.values.get("workspace").filter(|v| *v != "current") {
            prefs.workspace = desktop(v);
            if prefs.workspace.is_none() {
                prefs.invalid("workspace")
            }
        }
        if let Some(v) = prefs.values.get("origin") {
            prefs.position = Position::parse(v);
            if prefs.position.is_none() {
                prefs.invalid("origin")
            }
        }
        prefs
    }
    pub fn read_only(&mut self) {
        self.writable = false;
    }
    pub fn is_writable(&self) -> bool {
        self.writable
    }
    pub(crate) fn autonomy_enabled(&self) -> bool {
        self.valid
            && self
                .values
                .get("autonomy")
                .map_or(self.canonical_daily, |v| v == "on")
    }
    fn invalid(&mut self, key: &str) {
        self.valid = false;
        eprintln!("[SETTINGS] Invalid {key}, using defaults for affected values. Read-only for this launch.");
        self.writable = false;
    }
    pub fn fallback(&mut self, keys: &[&str]) {
        self.invalid(&keys.join(", "));
        for k in keys {
            self.values.remove(*k);
        }
    }
    pub fn value(&self, k: &str) -> Option<String> {
        self.values.get(k).cloned().or_else(|| {
            KEYS.iter()
                .find(|(key, v)| *key == k && !v.is_empty())
                .map(|(_, v)| v.to_string())
        })
    }
    pub(crate) fn restore(&self, local: Position) -> Option<Point> {
        let p = self.position.as_ref()?;
        if self.workspace.is_some_and(|w| w != local.desktop)
            || *p
                != (Position {
                    point: p.point,
                    edge: p.edge,
                    ..local.clone()
                })
        {
            return None;
        }
        Some(
            crate::checked_probe_bounds(local.area, Size::new(local.edge, local.edge))
                .ok()?
                .clamp(p.point),
        )
    }
    pub(crate) fn position(&mut self, p: Option<Position>) {
        let p = p.filter(|p| self.workspace.is_none_or(|w| p.desktop == w));
        if self.position != p {
            self.position = p;
            self.dirty = true;
        }
    }
    pub(crate) fn confirmed(&mut self, origin: Origin, cmd: Command, target: u32, status: Status) {
        if status != Status::Success || !matches!(origin, Origin::Ipc(_) | Origin::Popup) {
            return;
        }
        let old = (self.forced, self.workspace);
        match cmd {
            Command::LayerAbove | Command::LayerBelow | Command::LayerNormal => {
                self.forced = Some(cmd)
            }
            Command::Recover => {
                self.workspace = None;
                self.forced = Some(Command::LayerAbove)
            }
            Command::BringHere => self.workspace = None,
            Command::Send => self.workspace = Some(target),
            Command::BringTop => self.forced = Some(Command::LayerAbove),
            Command::Hide | Command::Show => return,
        }
        if matches!(cmd, Command::Send | Command::BringHere | Command::Recover)
            && self.position.as_ref().is_some_and(|p| p.desktop != target)
        {
            self.position(None)
        }
        self.dirty |= old != (self.forced, self.workspace);
    }
    pub(crate) fn character(&mut self) {
        self.dirty |= self.forced.take().is_some()
    }
    fn encode(&self) -> Vec<u8> {
        let mut buf = String::from(concat!(
            "# Edit after Quit. Saving rewrites keys and comments. ",
            "Size, movement and pace apply on restart.\nversion=1\n"
        ));
        for (k, _) in KEYS {
            if let Some(v) = self.value(k) {
                buf.push_str(&format!("{k}={v}\n"))
            }
        }
        match self.values.get("autonomy").map(String::as_str) {
            Some("off") => buf.push_str("autonomy=off\n"),
            Some("on") if !self.canonical_daily => buf.push_str("autonomy=on\n"),
            _ => {}
        }
        let policy = match self.forced {
            None => "character",
            Some(Command::LayerBelow) => "force-below",
            Some(Command::LayerNormal) => "force-normal",
            _ => "force-above",
        };
        let workspace = self
            .workspace
            .map_or("current".to_owned(), |n| (n + 1).to_string());
        buf.push_str(&format!("layer_policy={policy}\nworkspace={workspace}\n"));
        if let Some(p) = &self.position {
            buf.push_str(&format!("origin={}\n", p.encode()))
        }
        buf.into_bytes()
    }
    pub(crate) fn needs_save(&self) -> bool {
        self.writable && self.dirty
    }
    pub(crate) fn save(&mut self) {
        if self.needs_save() {
            self.dirty = false;
            if let Err(e) = self.replace(|file| file.sync_all(), |dir| dir.sync_all()) {
                eprintln!("[SETTINGS] Save failed: {e}");
            }
        }
    }
    fn replace(
        &mut self,
        sync: impl FnOnce(&File) -> io::Result<()>,
        sync_dir: impl FnOnce(&File) -> io::Result<()>,
    ) -> io::Result<()> {
        let bytes = self.encode();
        if bytes.len() > LIMIT as usize {
            return Err(io::Error::other("encoded file exceeds limit"));
        }
        let dir = self
            .path
            .parent()
            .ok_or_else(|| io::Error::other("missing parent"))?;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        let lock = dir.join("settings.lock");
        if self.path == lock || fs::symlink_metadata(&lock).is_ok_and(|m| !m.is_file()) {
            return Err(io::Error::other("unsafe settings lock"));
        }
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(lock)?;
        lock.try_lock()?;
        let current = read(&self.path);
        if current.as_ref().ok() != Some(&self.expected) {
            self.writable = false;
            return Err(io::Error::other(
                "settings changed or unreadable, disabling further saves until restart",
            ));
        }
        let tmp = dir.join(format!(".settings.{}.tmp", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        if let Err(e) = file
            .write_all(&bytes)
            .and_then(|_| sync(&file))
            .and_then(|_| fs::rename(&tmp, &self.path))
        {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        if let Err(e) = File::open(dir).and_then(|d| sync_dir(&d)).and_then(|_| {
            if read(&self.path)?.as_ref() == Some(&bytes) {
                Ok(())
            } else {
                Err(io::Error::other("replacement changed"))
            }
        }) {
            self.writable = false;
            return Err(io::Error::other(format!(
                "replaced, durability uncertain, further saves disabled: {e}"
            )));
        }
        self.expected = Some(bytes);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    fn fixture(name: &str) -> PathBuf {
        std::env::temp_dir()
            .join(format!(
                "roomie-{name}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ))
            .join("settings.conf")
    }
    #[test]
    fn daily_atomic_absent_repeat_lock_edit_and_durability() {
        let path = fixture("atomic");
        let mut p = Preferences::load(path.clone(), true);
        let mut concurrent = Preferences::load(path.clone(), true);
        p.confirmed(Origin::Popup, Command::LayerBelow, 0, Status::Success);
        p.save();
        let lock = path.with_file_name("settings.lock");
        let inode = fs::metadata(&lock).unwrap().ino();
        let prior = fs::read(&path).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            Preferences::load(path.clone(), true).forced,
            Some(Command::LayerBelow)
        );
        concurrent.character();
        concurrent.save();
        assert!(!concurrent.writable);
        p.character();
        let other = File::open(&lock).unwrap();
        other.try_lock().unwrap();
        p.save();
        assert_eq!(fs::read(&path).unwrap(), prior);
        drop(other);
        p.confirmed(Origin::Popup, Command::LayerNormal, 0, Status::Success);
        p.save();
        assert_eq!(fs::metadata(lock).unwrap().ino(), inode);
        assert_eq!(
            Preferences::load(path.clone(), true).forced,
            Some(Command::LayerNormal)
        );
        let before = fs::read(&path).unwrap();
        p.character();
        let fault = |_: &File| Err(io::Error::other("sync failure"));
        assert!(p.replace(fault, File::sync_all).is_err());
        assert!(p.writable);
        assert_eq!(fs::read(&path).unwrap(), before);
        assert!(p
            .replace(File::sync_all, fault)
            .unwrap_err()
            .to_string()
            .contains("uncertain"));
        assert!(!p.writable);
        let mut p = Preferences::load(path.clone(), true);
        assert_eq!(p.forced, None);
        let edited = b"version=1\n# independent edit\n";
        fs::write(&path, edited).unwrap();
        p.confirmed(Origin::Popup, Command::LayerBelow, 0, Status::Success);
        p.save();
        assert!(!p.writable);
        p.character();
        p.save();
        assert_eq!(fs::read(&path).unwrap(), edited);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
    #[test]
    fn autonomy_activation_and_encoding_preserve_canonical_default_and_explicit_values() {
        let path = fixture("autonomy");
        fs::create_dir(path.parent().unwrap()).unwrap();
        let enabled = |prefs: Option<&Preferences>, semantics, stdin| {
            crate::autonomy_enabled(
                crate::direct::IntentOptions {
                    semantics,
                    stdin,
                    ..Default::default()
                },
                prefs,
            )
        };
        let missing = Preferences::load(path.clone(), true);
        assert!(enabled(Some(&missing), true, false));
        assert!(!enabled(
            Some(&Preferences::load(path.clone(), false)),
            true,
            false
        ));
        assert!(!enabled(None, true, false));
        assert!(!enabled(Some(&missing), true, true));
        assert!(!enabled(Some(&missing), false, false));
        for (value, daily, expected, encoded) in [
            ("", true, true, None),
            ("autonomy=on\n", true, true, None),
            ("autonomy=off\n", true, false, Some("off")),
            ("", false, false, None),
            ("autonomy=on\n", false, true, Some("on")),
            ("autonomy=off\n", false, false, Some("off")),
        ] {
            fs::write(&path, format!("version=1\n{value}")).unwrap();
            let mut prefs = Preferences::load(path.clone(), daily);
            assert_eq!(enabled(Some(&prefs), true, false), expected);
            assert!(!enabled(Some(&prefs), true, true));
            let bytes = prefs.encode();
            let encoded_map = parse(&bytes).unwrap();
            assert_eq!(encoded_map.get("autonomy").map(String::as_str), encoded);
            fs::write(&path, bytes).unwrap();
            assert_eq!(
                Preferences::load(path.clone(), daily).autonomy_enabled(),
                expected
            );
            prefs.read_only();
            assert_eq!(prefs.autonomy_enabled(), expected);
        }
        for invalid in [
            "version=1\nautonomy=maybe\n",
            "version=1\nunknown=key\n",
            "version=2",
        ] {
            fs::write(&path, invalid).unwrap();
            let mut prefs = Preferences::load(path.clone(), true);
            assert!(!prefs.autonomy_enabled());
            assert!(!prefs.is_writable());
            prefs.character();
            prefs.save();
            assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
        }
        fs::write(&path, "version=1\ncanvas_size=broken\n").unwrap();
        let mut prefs = Preferences::load(path.clone(), true);
        // The direct launcher validates these existing keys and reports its fallback.
        prefs.fallback(&["canvas_size"]);
        assert!(!prefs.autonomy_enabled());
        assert_eq!(prefs.value("canvas_size").as_deref(), Some("380"));
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        let prefs = Preferences::load(path.clone(), true);
        assert!(!prefs.autonomy_enabled());
        assert!(!prefs.is_writable());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn daily_bounded_invalid_alternate_and_canonical() {
        let path = fixture("parse");
        fs::create_dir(path.parent().unwrap()).unwrap();
        for bad in [
            "",
            "version=2",
            "version=1\nunknown=yes",
            "version=1\nversion=1",
            "version=1\nworkspace=0",
            "version=1\norigin=1,2",
            "version=1\nlayer_policy=other",
            &"#".repeat(8193),
        ] {
            fs::write(&path, bad).unwrap();
            let mut p = Preferences::load(path.clone(), true);
            assert!(!p.writable);
            p.character();
            p.save();
            assert_eq!(fs::read_to_string(&path).unwrap(), bad);
        }
        let valid = "# comment\nversion=1\ncanvas_size=402\nworkspace=4\n";
        fs::write(&path, valid).unwrap();
        let mut read_only = Preferences::load(path.clone(), false);
        read_only.character();
        read_only.save();
        assert_eq!(fs::read_to_string(&path).unwrap(), valid);
        let mut p = Preferences::load(path.clone(), true);
        p.character();
        p.save();
        assert_eq!(p.workspace, Some(3));
        let txt = fs::read_to_string(&path).unwrap();
        assert!(txt.contains("canvas_size=402") && !txt.contains("# comment"));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
    #[test]
    fn daily_confirmed_preferences_restore_clamp_and_arbitration() {
        let path = fixture("policy");
        let mut p = Preferences::load(path.clone(), true);
        let user = Origin::Ipc(crate::control::Request {
            command: Command::Send,
            request_id: 1,
            reply_xid: 2,
            epoch: 3,
        });
        for o in [Origin::Startup, Origin::Character] {
            p.confirmed(o, Command::LayerNormal, 0, Status::Success);
            p.confirmed(o, Command::Send, 2, Status::Success);
        }
        for status in [Status::Partial, Status::Failed, Status::Busy] {
            p.confirmed(user, Command::Send, 2, status);
            p.confirmed(user, Command::LayerBelow, 0, status);
        }
        p.save();
        assert!(!path.exists());
        assert_eq!((p.workspace, p.forced), (None, Some(Command::LayerAbove)));
        p.confirmed(user, Command::Send, 2, Status::Success);
        p.confirmed(user, Command::LayerNormal, 0, Status::Success);
        p.save();
        let mut p = Preferences::load(path.clone(), true);
        assert_eq!(
            (p.workspace, p.forced),
            (Some(2), Some(Command::LayerNormal))
        );
        p.confirmed(user, Command::BringTop, 0, Status::Success);
        assert_eq!(p.workspace, Some(2));
        p.confirmed(user, Command::BringHere, 0, Status::Success);
        assert_eq!(p.workspace, None);
        p.character();
        let area = Rect::new(0, 0, 800, 600);
        let pos = Position {
            desktop: 2,
            count: 4,
            point: Point::new(500, 300),
            edge: 300,
            area,
            monitor: area,
            name: "fixture".to_owned(),
        };
        p.position(Some(pos.clone()));
        p.save();
        let mut p = Preferences::load(path.clone(), true);
        assert_eq!(
            p.restore(Position {
                edge: 400,
                ..pos.clone()
            }),
            Some(Point::new(400, 200))
        );
        assert_eq!(
            p.restore(Position {
                count: 5,
                ..pos.clone()
            }),
            None
        );
        assert_eq!(
            p.restore(Position {
                desktop: 0,
                ..pos.clone()
            }),
            None
        );
        assert!(!Position {
            name: "0xabc".into(),
            ..pos
        }
        .valid());
        p.confirmed(user, Command::Recover, 0, Status::Success);
        assert_eq!((p.workspace, p.forced), (None, Some(Command::LayerAbove)));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}

//! Opt-in daily preferences. Only the owner writes. Launch-specific numeric
//! validation stays with the direct launcher's existing getters.
//!
//! One small file per character may override her ground gravity. It belongs to
//! the user and is only read.

use crate::{
    control::{Command, Origin, Status},
    geometry::{Point, Rect, Size},
    x11::monitors::DesktopLayout,
};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    ops::RangeInclusive,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

#[cfg(target_os = "linux")]
use crate::diagnostics::Fault;
use std::os::fd::OwnedFd;

pub(crate) fn desktop(v: &str) -> Option<u32> {
    if !v.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    v.parse::<u32>().ok()?.checked_sub(1)
}

const LIMIT: u64 = 8192;
const CHARACTERS: &str = "characters";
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
            && crate::desktop::checked_probe_bounds(self.area, Size::new(n, n))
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
            area: layout.usable_area(),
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
fn parse(bytes: &[u8], known: impl Fn(&str) -> bool) -> Option<BTreeMap<String, String>> {
    let mut map = BTreeMap::new();
    for line in std::str::from_utf8(bytes).ok()?.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (k, v) = line.split_once('=')?;
        let k = k.trim();
        if k != "version" && !known(k) {
            return None;
        }
        if map.insert(k.to_owned(), v.trim().to_owned()).is_some() {
            return None;
        }
    }
    (map.get("version")? == "1").then_some(map)
}
fn parse_settings(bytes: &[u8]) -> Option<BTreeMap<String, String>> {
    parse(bytes, |k| {
        matches!(k, "workspace" | "layer_policy" | "origin" | "autonomy")
            || KEYS.iter().any(|(key, _)| *key == k)
    })
}
fn builtin(k: &str) -> Option<&'static str> {
    KEYS.iter()
        .find(|(key, v)| *key == k && !v.is_empty())
        .map(|(_, v)| *v)
}

/// Ground gravity the engine is qualified for, in root px/s². It holds for a
/// character's default and her user file. The environment and `settings.conf`
/// accept any positive number, as before.
const GROUND_GRAVITY: RangeInclusive<u32> = 600..=9600;

/// What a character declares about herself. The identifier names her user file,
/// so only a checked one can exist. It grants nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Character {
    id: String,
    ground_gravity: u32,
}
impl Character {
    pub fn new(id: &str, ground_gravity: u32) -> Result<Self, String> {
        let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
        if !(1..=64).contains(&id.len())
            || !id.bytes().all(|b| plain(b) || b"_-".contains(&b))
            || !plain(id.as_bytes()[0])
        {
            return Err(format!(
                "Invalid character id {id:?}: expected [a-z0-9][a-z0-9_-]{{0,63}}"
            ));
        }
        if !GROUND_GRAVITY.contains(&ground_gravity) {
            return Err(format!(
                "Invalid character ground gravity {ground_gravity}: expected 600 to 9600"
            ));
        }
        Ok(Self {
            id: id.to_owned(),
            ground_gravity,
        })
    }
    fn file(&self) -> String {
        format!("{}.conf", self.id)
    }
}

/// The `characters` folder beside `settings.conf`, pinned by its descriptor.
/// Neither it nor a file in it is reached through a link.
#[cfg(target_os = "linux")]
fn open_characters(folder: &Path) -> io::Result<Option<OwnedFd>> {
    use rustix::{
        fs::{open, Mode, OFlags},
        io::Errno,
    };
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    match open(folder.join(CHARACTERS), flags, Mode::empty()) {
        Ok(dir) => Ok(Some(dir)),
        Err(Errno::NOENT) => Ok(None),
        Err(Errno::NOTDIR | Errno::LOOP) => {
            Err(io::Error::other("characters must be a folder, not a link"))
        }
        Err(e) => Err(e.into()),
    }
}
/// The type is checked on the opened file, so a pipe or a late replacement can
/// neither block nor be read.
#[cfg(target_os = "linux")]
fn read_character(dir: &OwnedFd, name: &str) -> io::Result<Option<Vec<u8>>> {
    use rustix::{
        fs::{fstat, openat, FileType, Mode, OFlags},
        io::Errno,
    };
    let flags =
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
    let file = match openat(dir, name, flags, Mode::empty()) {
        Ok(file) => file,
        Err(Errno::NOENT) => return Ok(None),
        Err(Errno::LOOP) => return Err(io::Error::other("links are not followed")),
        Err(e) => return Err(e.into()),
    };
    if FileType::from_raw_mode(fstat(&file)?.st_mode) != FileType::RegularFile {
        return Err(io::Error::other("expected a regular file"));
    }
    let mut bytes = Vec::new();
    File::from(file).take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() > LIMIT as usize {
        return Err(io::Error::other("larger than 8192 bytes"));
    }
    Ok(Some(bytes))
}
#[cfg(target_os = "linux")]
fn character_bytes(folder: &Path, character: &Character) -> io::Result<Option<Vec<u8>>> {
    match open_characters(folder)? {
        Some(dir) => read_character(&dir, &character.file()),
        None => Ok(None),
    }
}
#[cfg(not(target_os = "linux"))]
fn character_bytes(_: &Path, _: &Character) -> io::Result<Option<Vec<u8>>> {
    Err(io::ErrorKind::Unsupported.into())
}

/// The user's ground gravity for one character, or none if the file or the line
/// is missing. Read once at start, never written.
fn character_gravity(folder: &Path, character: &Character) -> Result<Option<u32>, String> {
    let Some(bytes) = character_bytes(folder, character).map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let map = parse(&bytes, |k| k == "gravity")
        .ok_or("expected version=1 and at most one gravity line, nothing else")?;
    map.get("gravity")
        .map(|v| {
            Some(v)
                .filter(|v| v.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|v| v.parse().ok())
                .filter(|v| GROUND_GRAVITY.contains(v))
                .ok_or_else(|| "gravity must be a whole number from 600 to 9600".to_owned())
        })
        .transpose()
}

/// Ground gravity for this launch, where it came from, and what to tell the
/// user about a setting that does not act.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroundGravity {
    pub value: u32,
    /// `environment`, `character`, `package`, `settings` or `default`.
    pub source: &'static str,
    pub notice: Option<String>,
}

/// Decide ground gravity once, after content admission. A character who
/// declares her own uses her user file and then her default. Any other content
/// uses `settings.conf` and then the built-in value. `environment` is already
/// validated and wins over both. Without preferences no file is opened.
///
/// This never changes the preferences, so a bad character file leaves saving
/// and the routine alone.
pub fn ground_gravity(
    environment: Option<u32>,
    character: Option<&Character>,
    preferences: Option<&Preferences>,
) -> GroundGravity {
    let decided = |value, source, notice| GroundGravity {
        value,
        source,
        notice,
    };
    if let Some(value) = environment {
        return decided(value, "environment", None);
    }
    let stored = preferences
        .and_then(|p| p.stored("gravity"))
        .and_then(|v| v.parse().ok());
    let Some(character) = character else {
        return match stored {
            Some(value) => decided(value, "settings", None),
            None => decided(
                builtin("gravity")
                    .and_then(|v| v.parse().ok())
                    .expect("built-in gravity"),
                "default",
                None,
            ),
        };
    };
    let default = character.ground_gravity;
    let Some(folder) = preferences.and_then(|p| p.path.parent()) else {
        return decided(default, "package", None);
    };
    let file = folder.join(CHARACTERS).join(character.file());
    match character_gravity(folder, character) {
        Ok(Some(value)) => decided(value, "character", None),
        Ok(None) => decided(
            default,
            "package",
            stored.filter(|v| *v != default).map(|v| {
                format!(
                    "settings.conf gravity={v} is not used for this character. Hers goes in {}",
                    file.display()
                )
            }),
        ),
        Err(reason) => decided(
            default,
            "package",
            Some(format!("Ignored {}: {reason}", file.display())),
        ),
    }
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
                let Some(map) = parse_settings(&bytes) else {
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
        loud!(Err, "[SETTINGS] Invalid {key}, using defaults for affected values. Read-only for this launch.");
        self.writable = false;
    }
    pub fn fallback(&mut self, keys: &[&str]) {
        self.invalid(&keys.join(", "));
        for k in keys {
            self.values.remove(*k);
        }
    }
    pub fn value(&self, k: &str) -> Option<String> {
        self.stored(k).or_else(|| builtin(k)).map(str::to_owned)
    }
    /// A value the file really holds and whose group passed validation. Unlike
    /// `value`, it never fills in a default.
    fn stored(&self, k: &str) -> Option<&str> {
        self.values.get(k).map(String::as_str)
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
            crate::desktop::checked_probe_bounds(local.area, Size::new(local.edge, local.edge))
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
                failed!(Err, "[SETTINGS] Save failed", e, Fault::SettingsIo);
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
            let encoded_map = parse_settings(&bytes).unwrap();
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

    fn vanilla(gravity: u32) -> Character {
        Character::new("vanilla", gravity).unwrap()
    }
    fn write_character(folder: &Path, text: impl AsRef<[u8]>) -> PathBuf {
        let dir = folder.join(CHARACTERS);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vanilla.conf");
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn character_identifiers_and_defaults_are_checked_and_never_corrected() {
        for id in ["v", "0", "vanilla", "a_b-c", "9-_", &"a".repeat(64)] {
            assert_eq!(
                Character::new(id, 1200).unwrap().file(),
                format!("{id}.conf")
            );
        }
        for id in [
            "",
            &"a".repeat(65),
            "Vanilla",
            "vanill\u{e1}",
            "a b",
            " a",
            "a.b",
            ".",
            "..",
            "../a",
            "a/b",
            "/a",
            "-a",
            "_a",
            "a\0",
            "a\n",
            "\u{0661}",
        ] {
            assert!(Character::new(id, 1200).is_err(), "{id:?}");
        }
        for (gravity, good) in [
            (0, false),
            (599, false),
            (600, true),
            (9600, true),
            (9601, false),
            (u32::MAX, false),
        ] {
            assert_eq!(Character::new("vanilla", gravity).is_ok(), good);
        }
    }

    #[test]
    fn character_file_grammar_is_strict() {
        let path = fixture("character-grammar");
        let folder = path.parent().unwrap();
        for (text, expected) in [
            ("version=1", None),
            ("version=1\ngravity=600\n", Some(600)),
            ("version=1\ngravity=9600", Some(9600)),
            ("version=1\r\ngravity=1200\r\n", Some(1200)),
            (
                "# mine\n\n  gravity = 1800  \n#gravity=700\n version = 1 \n",
                Some(1800),
            ),
        ] {
            write_character(folder, text);
            assert_eq!(
                character_gravity(folder, &vanilla(1200)),
                Ok(expected),
                "{text:?}"
            );
        }
        for text in [
            "",
            "gravity=1800",
            "version=2\ngravity=1800",
            "version=\ngravity=1800",
            "version=1\nversion=1",
            "version=1\ngravity=1800\ngravity=1800",
            "version=1\nwalk_multiplier=2",
            "version=1\nGravity=1800",
            "version=1\ngravity",
            "version=1\ngravity=",
            "version=1\ngravity=0",
            "version=1\ngravity=599",
            "version=1\ngravity=9601",
            "version=1\ngravity=+1800",
            "version=1\ngravity=-1800",
            "version=1\ngravity=1800.0",
            "version=1\ngravity=1_800",
            "version=1\ngravity=1800 # mine",
            "version=1\ngravity=\u{0661}200",
            "version=1\ngravity=4294968496",
        ] {
            write_character(folder, text);
            assert!(
                character_gravity(folder, &vanilla(1200)).is_err(),
                "{text:?}"
            );
        }
        write_character(folder, b"version=1\n# \xff\n");
        assert!(character_gravity(folder, &vanilla(1200)).is_err());
        fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn character_file_opening_never_follows_links_blocks_or_reads_beyond_the_limit() {
        use rustix::fs::{mknodat, FileType, Mode, CWD};
        use std::os::unix::fs::symlink;
        let root = fixture("character-opening");
        let root = root.parent().unwrap();
        fs::create_dir(root).unwrap();
        let folder = |name: &str| {
            let folder = root.join(name);
            fs::create_dir(&folder).unwrap();
            folder
        };
        let pipe = |path: PathBuf| {
            mknodat(CWD, path, FileType::Fifo, Mode::from_raw_mode(0o600), 0).unwrap()
        };
        // A blocking open must fail the test instead of hanging it.
        let read = |folder: &Path| {
            let (send, receive) = std::sync::mpsc::channel();
            let folder = folder.to_owned();
            std::thread::spawn(move || send.send(character_gravity(&folder, &vanilla(1200))));
            receive
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("blocked")
        };
        let good = "version=1\ngravity=1800";
        let sized = |bytes: usize| format!("{good}\n#{}", "x".repeat(bytes - good.len() - 2));

        let regular = folder("regular");
        let target = write_character(&regular, good);
        assert_eq!(read(&regular), Ok(Some(1800)));
        assert_eq!(read(&root.join("no-settings-folder")), Ok(None));
        assert_eq!(read(&folder("no-characters")), Ok(None));
        let other = folder("another-character");
        fs::rename(
            write_character(&other, good),
            other.join("characters/hina.conf"),
        )
        .unwrap();
        assert_eq!(read(&other), Ok(None));
        let exact = folder("exact");
        write_character(&exact, sized(8192));
        assert_eq!(read(&exact), Ok(Some(1800)));

        let refused = |folder: &Path, why: &str| {
            let error = read(folder).unwrap_err();
            assert!(error.contains(why), "{}: {error}", folder.display());
        };
        let over = folder("over");
        write_character(&over, sized(8193));
        refused(&over, "larger than 8192");
        let linked = folder("linked-folder");
        symlink(regular.join(CHARACTERS), linked.join(CHARACTERS)).unwrap();
        refused(&linked, "must be a folder");
        let dangling = folder("dangling-folder");
        symlink(root.join("nowhere"), dangling.join(CHARACTERS)).unwrap();
        refused(&dangling, "must be a folder");
        let plain = folder("file-as-folder");
        fs::write(plain.join(CHARACTERS), good).unwrap();
        refused(&plain, "must be a folder");
        let piped = folder("pipe-as-folder");
        pipe(piped.join(CHARACTERS));
        refused(&piped, "must be a folder");
        let link = folder("linked-file");
        fs::create_dir(link.join(CHARACTERS)).unwrap();
        symlink(&target, link.join("characters/vanilla.conf")).unwrap();
        refused(&link, "links are not followed");
        let fifo = folder("pipe");
        fs::create_dir(fifo.join(CHARACTERS)).unwrap();
        pipe(fifo.join("characters/vanilla.conf"));
        refused(&fifo, "expected a regular file");
        let directory = folder("directory");
        fs::create_dir_all(directory.join("characters/vanilla.conf")).unwrap();
        refused(&directory, "expected a regular file");
        let secret = folder("unreadable");
        let path = write_character(&secret, good);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        if File::open(&path).is_err() {
            refused(&secret, "ermission denied");
        }

        // The folder is replaced after it was opened: the original is read.
        let swapped = folder("swapped");
        write_character(&swapped, good);
        let dir = open_characters(&swapped).unwrap().unwrap();
        fs::rename(swapped.join(CHARACTERS), swapped.join("old")).unwrap();
        write_character(&swapped, "version=1\ngravity=9600");
        assert_eq!(
            read_character(&dir, "vanilla.conf").unwrap().unwrap(),
            good.as_bytes()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ground_gravity_precedence_depends_only_on_whether_she_declares_her_own() {
        let path = fixture("precedence");
        let folder = path.parent().unwrap().to_owned();
        fs::create_dir(&folder).unwrap();
        let decide = |environment, character: Option<&Character>, prefs: Option<&Preferences>| {
            let g = ground_gravity(environment, character, prefs);
            (g.value, g.source, g.notice)
        };
        let her = vanilla(1800);
        for settings in [None, Some(1200), Some(2400)] {
            for file in [None, Some(1200), Some(700)] {
                match settings {
                    Some(g) => fs::write(&path, format!("version=1\ngravity={g}\n")).unwrap(),
                    None => drop(fs::remove_file(&path)),
                }
                match file {
                    Some(g) => drop(write_character(&folder, format!("version=1\ngravity={g}"))),
                    None => drop(fs::remove_dir_all(folder.join(CHARACTERS))),
                }
                let prefs = Preferences::load(path.clone(), true);
                let prefs = Some(&prefs);
                // Any positive number, also outside the range.
                for her in [Some(&her), None] {
                    for given in [1, 1200, u32::MAX] {
                        assert_eq!(
                            decide(Some(given), her, prefs),
                            (given, "environment", None)
                        );
                    }
                }
                let v7 = decide(None, Some(&her), prefs);
                match file {
                    Some(g) => assert_eq!(v7, (g, "character", None)),
                    None => {
                        assert_eq!((v7.0, v7.1), (1800, "package"));
                        let expected = settings.map(|g| {
                            format!(
                                "settings.conf gravity={g} is not used for this character. Hers goes in {}",
                                folder.join("characters/vanilla.conf").display()
                            )
                        });
                        assert_eq!(v7.2, expected);
                    }
                }
                let legacy = settings.map_or((1200, "default", None), |g| (g, "settings", None));
                assert_eq!(decide(None, None, prefs), legacy);
                // Without preferences nothing is read, even where a file exists.
                assert_eq!(decide(None, Some(&her), None), (1800, "package", None));
                assert_eq!(decide(None, None, None), (1200, "default", None));
            }
        }
        // Each character has her own file and default.
        write_character(&folder, "version=1\ngravity=700");
        fs::write(folder.join("characters/hina.conf"), "version=1").unwrap();
        fs::remove_file(&path).unwrap();
        let prefs = Preferences::load(path, true);
        let hina = Character::new("hina", 900).unwrap();
        assert_eq!(decide(None, Some(&her), Some(&prefs)).0, 700);
        assert_eq!(
            decide(None, Some(&hina), Some(&prefs)),
            (900, "package", None)
        );
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn unused_global_gravity_is_announced_only_when_it_is_really_stored() {
        let path = fixture("notice");
        let folder = path.parent().unwrap();
        fs::create_dir(folder).unwrap();
        let notice = |prefs: &Preferences| {
            let g = ground_gravity(None, Some(&vanilla(1800)), Some(prefs));
            assert_eq!((g.value, g.source), (1800, "package"));
            g.notice
        };
        for (text, announced, legacy) in [
            (None, false, (1200, "default")),
            (Some("version=1\n"), false, (1200, "default")),
            (Some("version=1\ngravity=1200\n"), true, (1200, "settings")),
            (Some("version=1\ngravity=1800\n"), false, (1800, "settings")),
            (
                Some("version=1\ngravity=2400\nunknown=1\n"),
                false,
                (1200, "default"),
            ),
        ] {
            if let Some(text) = text {
                fs::write(&path, text).unwrap();
            }
            let prefs = Preferences::load(path.clone(), true);
            assert_eq!(notice(&prefs).is_some(), announced, "{text:?}");
            let old = ground_gravity(None, None, Some(&prefs));
            assert_eq!(
                (old.value, old.source, old.notice),
                (legacy.0, legacy.1, None)
            );
        }
        // A dropped group counts as absent, like a missing line.
        fs::write(&path, "version=1\ngravity=2400\nmovement_hz=0\n").unwrap();
        let mut prefs = Preferences::load(path.clone(), true);
        prefs.fallback(&["movement_mode", "gravity", "movement_hz"]);
        assert_eq!(notice(&prefs), None);
        assert_eq!(ground_gravity(None, None, Some(&prefs)).source, "default");
        assert!(!prefs.is_writable());
        // An invalid character file is announced alone.
        fs::write(&path, "version=1\ngravity=2400\n").unwrap();
        let file = write_character(folder, "version=1\ngravity=70");
        let prefs = Preferences::load(path.clone(), true);
        assert_eq!(
            notice(&prefs).unwrap(),
            format!(
                "Ignored {}: gravity must be a whole number from 600 to 9600",
                file.display()
            )
        );
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn character_files_leave_preferences_saving_and_the_routine_alone() {
        let path = fixture("isolation");
        let folder = path.parent().unwrap();
        fs::create_dir(folder).unwrap();
        let saved = |character: Option<&str>, declares: bool, global: &str| {
            let _ = fs::remove_dir_all(folder.join(CHARACTERS));
            fs::write(&path, format!("version=1\n{global}")).unwrap();
            let file = character.map(|text| write_character(folder, text));
            let mut prefs = Preferences::load(path.clone(), true);
            let her = vanilla(1800);
            ground_gravity(None, declares.then_some(&her), Some(&prefs));
            assert!(prefs.is_writable() && prefs.autonomy_enabled());
            prefs.character();
            prefs.save();
            assert!(prefs.is_writable());
            // The user's file is never written or accompanied by another one.
            if let (Some(text), Some(file)) = (character, file) {
                assert_eq!(fs::read_to_string(file).unwrap(), text);
                assert_eq!(fs::read_dir(folder.join(CHARACTERS)).unwrap().count(), 1);
            }
            fs::read_to_string(&path).unwrap()
        };
        for (global, written) in [
            ("", "gravity=1200\n"),
            ("gravity=1200\n", "gravity=1200\n"),
            ("gravity=1800\n", "gravity=1800\n"),
            ("gravity=300\n", "gravity=300\n"),
        ] {
            let plain = saved(None, false, global);
            assert!(plain.contains(written));
            for character in [None, Some("version=1\ngravity=700"), Some("broken")] {
                for declares in [false, true] {
                    assert_eq!(saved(character, declares, global), plain);
                }
            }
        }
        fs::remove_dir_all(folder).unwrap();
    }

    /// Condition N04: one qualification covers the whole range because a fall
    /// is monotone, clamped to the floor and depends on nothing else.
    #[test]
    fn falls_land_exactly_and_change_steadily_over_the_whole_character_range() {
        use crate::{geometry::ValidOriginBounds, movement::MovementMode};
        use std::time::{Duration, Instant};
        let fall = |gravity: u32, height: i32, wake: Duration| {
            let settings =
                crate::direct::MovementSettings::new(MovementMode::Ground, Some(gravity), None)
                    .unwrap();
            let mut ground = settings.ground().unwrap();
            let mut now = Instant::now();
            let begun = now;
            let mut at = Point::new(7, 0);
            ground.request_evaluation();
            ground.evaluate(at, ValidOriginBounds::new(0, 100, 0, height), now);
            let mut largest = 0;
            while ground.falling() {
                now += wake.max(settings.period());
                if let Some(to) = ground.step(at, now) {
                    assert!(to.x == 7 && to.y > at.y && to.y <= height);
                    largest = largest.max(to.y - at.y);
                    at = to;
                    ground.step_confirmed(at, now);
                }
                assert!(now - begun < Duration::from_secs(60));
            }
            assert_eq!(at.y, height);
            (now - begun, largest)
        };
        for height in [1, 644, 1780] {
            for wake in [16_666_667, 66_666_667, 250_000_000] {
                let wake = Duration::from_nanos(wake);
                let falls: Vec<_> = GROUND_GRAVITY
                    .step_by(100)
                    .map(|g| fall(g, height, wake))
                    .collect();
                assert_eq!(falls.len(), 91);
                for pair in falls.windows(2) {
                    // A higher value never takes longer.
                    assert!(pair[1].0 <= pair[0].0);
                }
            }
        }
        // The figures of the approved design, at the ends of the range.
        let period = Duration::from_nanos(16_666_667);
        for (gravity, height, ms, step) in [
            (600, 644, 1470, 15),
            (600, 1780, 2440, 24),
            (9600, 644, 370, 59),
            (9600, 1780, 610, 97),
        ] {
            let (time, largest) = fall(gravity, height, period);
            assert!(time.as_millis().abs_diff(ms) <= 25, "{gravity} {time:?}");
            assert!((largest - step).abs() <= 3, "{gravity} {largest}");
        }
    }
}

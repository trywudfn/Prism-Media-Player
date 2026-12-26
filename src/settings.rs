//! Bounded, local-only player preferences and opaque resume bookmarks.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptHash, BCryptOpenAlgorithmProvider, BCRYPT_SHA256_ALGORITHM,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetDriveTypeW, MoveFileExW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_SHARE_READ, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const MAX_SETTINGS_BYTES: usize = 128 * 1024;
const MAX_RESUME: usize = 128;
const MAX_PATH_UNITS: usize = 8192;
const MAX_COMPONENTS: usize = 128;
const SCHEMA: u32 = 1;
const MIN_RESUME_MS: i64 = 1000;
const DEFAULT_ACCENT: u32 = 133 | (186 << 8) | (213 << 16);
static TEMP_NONCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutAction {
    Open,
    Add,
    Playlist,
    Settings,
    PlayPause,
    Stop,
    Prev,
    Next,
    SeekBack,
    SeekForward,
    VolumeUp,
    VolumeDown,
    Mute,
    Fullscreen,
    FrameStep,
    LoopStart,
    LoopEnd,
    ClearLoop,
    MiniPlayer,
    PictureInPicture,
    AlwaysOnTop,
}
impl ShortcutAction {
    pub fn name(self) -> &'static str {
        match self {
            Self::Open => "Open files",
            Self::Add => "Add to playlist",
            Self::Playlist => "Playlist",
            Self::Settings => "Settings",
            Self::PlayPause => "Play / pause",
            Self::Stop => "Stop",
            Self::Prev => "Previous item",
            Self::Next => "Next item",
            Self::SeekBack => "Seek backward",
            Self::SeekForward => "Seek forward",
            Self::VolumeUp => "Volume up",
            Self::VolumeDown => "Volume down",
            Self::Mute => "Mute",
            Self::Fullscreen => "Fullscreen",
            Self::FrameStep => "Step forward one frame",
            Self::LoopStart => "Set A-B loop start",
            Self::LoopEnd => "Set A-B loop end",
            Self::ClearLoop => "Clear A-B loop",
            Self::MiniPlayer => "Mini-player",
            Self::PictureInPicture => "Picture in picture",
            Self::AlwaysOnTop => "Always on top",
        }
    }
}
const ACTIONS: [ShortcutAction; 21] = [
    ShortcutAction::Open,
    ShortcutAction::Add,
    ShortcutAction::Playlist,
    ShortcutAction::Settings,
    ShortcutAction::PlayPause,
    ShortcutAction::Stop,
    ShortcutAction::Prev,
    ShortcutAction::Next,
    ShortcutAction::SeekBack,
    ShortcutAction::SeekForward,
    ShortcutAction::VolumeUp,
    ShortcutAction::VolumeDown,
    ShortcutAction::Mute,
    ShortcutAction::Fullscreen,
    ShortcutAction::FrameStep,
    ShortcutAction::LoopStart,
    ShortcutAction::LoopEnd,
    ShortcutAction::ClearLoop,
    ShortcutAction::MiniPlayer,
    ShortcutAction::PictureInPicture,
    ShortcutAction::AlwaysOnTop,
];
const MOD_CTRL: u8 = 1;
const MOD_SHIFT: u8 = 2;
const MOD_ALT: u8 = 4;
const MODIFIERS: [(u8, &str); 5] = [
    (0, "No modifier"),
    (MOD_CTRL, "Ctrl"),
    (MOD_SHIFT, "Shift"),
    (MOD_CTRL | MOD_SHIFT, "Ctrl + Shift"),
    (MOD_ALT, "Alt"),
];
fn mods(ctrl: bool, shift: bool, alt: bool) -> u8 {
    u8::from(ctrl) * MOD_CTRL | u8::from(shift) * MOD_SHIFT | u8::from(alt) * MOD_ALT
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    action: ShortcutAction,
    key: u32,
    modifiers: u8,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bindings {
    entries: Vec<Binding>,
}

fn key_name(key: u32) -> Option<String> {
    match key {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(key).map(|c| c.to_string()),
        k if k >= VK_F1 as u32 && k <= VK_F12 as u32 => Some(format!("F{}", k - VK_F1 as u32 + 1)),
        k if k == VK_SPACE as u32 => Some("Space".into()),
        k if k == VK_LEFT as u32 => Some("Left".into()),
        k if k == VK_RIGHT as u32 => Some("Right".into()),
        k if k == VK_UP as u32 => Some("Up".into()),
        k if k == VK_DOWN as u32 => Some("Down".into()),
        _ => None,
    }
}
fn allowed(key: u32, m: u8) -> bool {
    key_name(key).is_some()
        && MODIFIERS.iter().any(|(v, _)| *v == m)
        && !(m == MOD_ALT
            && (key == VK_F4 as u32
                || key == VK_SPACE as u32
                || [VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN].contains(&(key as u16))))
}
fn chord_label(key: u32, m: u8) -> String {
    let mut result = String::new();
    if m & MOD_CTRL != 0 {
        result.push_str("Ctrl+");
    }
    if m & MOD_SHIFT != 0 {
        result.push_str("Shift+");
    }
    if m & MOD_ALT != 0 {
        result.push_str("Alt+");
    }
    result.push_str(&key_name(key).unwrap_or_else(|| "Reserved".into()));
    result
}
impl Default for Bindings {
    fn default() -> Self {
        use ShortcutAction::*;
        let cs = MOD_CTRL | MOD_SHIFT;
        let entries = [
            (Open, b'O' as u32, MOD_CTRL),
            (Add, b'O' as u32, cs),
            (Playlist, b'L' as u32, MOD_CTRL),
            (Settings, VK_F10 as u32, MOD_SHIFT),
            (PlayPause, VK_SPACE as u32, 0),
            (Stop, b'S' as u32, 0),
            (Prev, b'P' as u32, 0),
            (Next, b'N' as u32, 0),
            (SeekBack, VK_LEFT as u32, 0),
            (SeekForward, VK_RIGHT as u32, 0),
            (VolumeUp, VK_UP as u32, 0),
            (VolumeDown, VK_DOWN as u32, 0),
            (Mute, b'M' as u32, 0),
            (Fullscreen, VK_F11 as u32, 0),
            (FrameStep, VK_RIGHT as u32, MOD_CTRL),
            (LoopStart, b'A' as u32, cs),
            (LoopEnd, b'B' as u32, cs),
            (ClearLoop, b'C' as u32, cs),
            (MiniPlayer, b'M' as u32, cs),
            (PictureInPicture, b'P' as u32, cs),
            (AlwaysOnTop, b'T' as u32, cs),
        ]
        .into_iter()
        .map(|(action, key, modifiers)| Binding {
            action,
            key,
            modifiers,
        })
        .collect();
        Self { entries }
    }
}
impl Bindings {
    fn valid(&self) -> bool {
        if self.entries.len() != ACTIONS.len() {
            return false;
        }
        let mut actions = BTreeSet::new();
        let mut combinations = BTreeSet::new();
        self.entries.iter().all(|b| {
            allowed(b.key, b.modifiers)
                && actions.insert(b.action)
                && combinations.insert((b.key, b.modifiers))
        })
    }
    fn get(&self, action: ShortcutAction) -> Option<Binding> {
        self.entries.iter().find(|b| b.action == action).copied()
    }
    fn free(&self, action: ShortcutAction, key: u32, m: u8) -> bool {
        allowed(key, m)
            && !self
                .entries
                .iter()
                .any(|b| b.action != action && b.key == key && b.modifiers == m)
    }
    pub fn set(
        &mut self,
        action: ShortcutAction,
        key: u32,
        ctrl: bool,
        shift: bool,
        alt: bool,
    ) -> Result<(), String> {
        let modifiers = mods(ctrl, shift, alt);
        if !self.free(action, key, modifiers) {
            return Err("Reserved key or shortcut already assigned.".into());
        }
        let binding = self
            .entries
            .iter_mut()
            .find(|b| b.action == action)
            .ok_or("Unknown shortcut.")?;
        *binding = Binding {
            action,
            key,
            modifiers,
        };
        Ok(())
    }
    fn f_alias(&self) -> bool {
        self.get(ShortcutAction::Fullscreen)
            .is_some_and(|b| b.key == VK_F11 as u32 && b.modifiers == 0)
            && self.free(ShortcutAction::Fullscreen, b'F' as u32, 0)
    }
    pub fn resolve(&self, key: u32, ctrl: bool, shift: bool, alt: bool) -> Option<ShortcutAction> {
        let m = mods(ctrl, shift, alt);
        if m == 0 {
            use ShortcutAction::*;
            let fixed = match key {
                k if k == VK_MEDIA_PLAY_PAUSE as u32 => Some(PlayPause),
                k if k == VK_MEDIA_NEXT_TRACK as u32 => Some(Next),
                k if k == VK_MEDIA_PREV_TRACK as u32 => Some(Prev),
                k if k == VK_MEDIA_STOP as u32 => Some(Stop),
                k if k == VK_APPS as u32 => Some(Settings),
                _ => None,
            };
            if fixed.is_some() {
                return fixed;
            }
        }
        self.entries
            .iter()
            .find(|b| b.key == key && b.modifiers == m)
            .map(|b| b.action)
            .or_else(|| {
                if key == b'F' as u32 && m == 0 && self.f_alias() {
                    Some(ShortcutAction::Fullscreen)
                } else {
                    None
                }
            })
    }
    // Bare Space/arrows normally belong to focused native buttons/sliders.
    // Respect an explicitly different action when the user customizes them.
    pub fn overrides_native_key(&self, key: u32) -> bool {
        let default = match key {
            k if k == VK_SPACE as u32 => ShortcutAction::PlayPause,
            k if k == VK_LEFT as u32 => ShortcutAction::SeekBack,
            k if k == VK_RIGHT as u32 => ShortcutAction::SeekForward,
            k if k == VK_UP as u32 => ShortcutAction::VolumeUp,
            k if k == VK_DOWN as u32 => ShortcutAction::VolumeDown,
            _ => return false,
        };
        self.resolve(key, false, false, false)
            .is_some_and(|action| action != default)
    }
    pub fn label(&self, action: ShortcutAction) -> String {
        let Some(b) = self.get(action) else {
            return "Unassigned".into();
        };
        let mut text = chord_label(b.key, b.modifiers);
        if action == ShortcutAction::Fullscreen && self.f_alias() {
            text.push_str(" / F");
        }
        text
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResumeEntry {
    // SHA-256 of canonical local path, size and last-write time. Never raw path or title.
    key: String,
    position: i64,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Settings {
    schema: u32,
    pub light_theme: bool,
    pub accent: u32,
    pub resume_enabled: bool,
    pub thumbnails: bool,
    pub auto_hide_fullscreen: bool,
    pub always_on_top: bool,
    pub shortcuts: Bindings,
    resume: Vec<ResumeEntry>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            light_theme: false,
            accent: DEFAULT_ACCENT,
            resume_enabled: true,
            thumbnails: true,
            auto_hide_fullscreen: true,
            always_on_top: false,
            shortcuts: Bindings::default(),
            resume: Vec::new(),
        }
    }
}
enum SettingsReadError {
    Missing,
    Invalid,
}
impl SettingsReadError {
    fn from_io(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::NotFound {
            Self::Missing
        } else {
            Self::Invalid
        }
    }
}
fn valid_resume_key(key: &str) -> bool {
    key.len() == 64
        && key
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}
impl Settings {
    fn valid(&self) -> bool {
        if self.schema != SCHEMA
            || self.accent > 0x00ff_ffff
            || !self.shortcuts.valid()
            || self.resume.len() > MAX_RESUME
        {
            return false;
        }
        let mut keys = BTreeSet::new();
        self.resume
            .iter()
            .all(|e| valid_resume_key(&e.key) && e.position >= MIN_RESUME_MS && keys.insert(&e.key))
    }
    pub fn load(profile: Option<&Path>) -> Self {
        match Self::load_checked(profile) {
            Ok(settings) => settings,
            Err(SettingsReadError::Missing) => Self::default(),
            Err(SettingsReadError::Invalid) => {
                // A missing first-run file is different from an existing but
                // unreadable/corrupt profile. Do not silently re-enable resume
                // collection if the user's previous choice cannot be read.
                let mut settings = Self::default();
                settings.resume_enabled = false;
                settings
            }
        }
    }
    fn load_checked(profile: Option<&Path>) -> Result<Self, SettingsReadError> {
        let dir = profile_dir(profile).ok_or(SettingsReadError::Invalid)?;
        verify_dir(&dir, false).map_err(SettingsReadError::from_io)?;
        let path = dir.join("settings.json");
        let file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(SettingsReadError::from_io)?;
        let md = file.metadata().map_err(|_| SettingsReadError::Invalid)?;
        if !regular(&md) || md.len() > MAX_SETTINGS_BYTES as u64 {
            return Err(SettingsReadError::Invalid);
        }
        let mut bytes = Vec::with_capacity(md.len() as usize);
        file.take((MAX_SETTINGS_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| SettingsReadError::Invalid)?;
        if bytes.len() > MAX_SETTINGS_BYTES {
            return Err(SettingsReadError::Invalid);
        }
        let mut settings: Self =
            serde_json::from_slice(&bytes).map_err(|_| SettingsReadError::Invalid)?;
        if !settings.valid() {
            return Err(SettingsReadError::Invalid);
        }
        if !settings.resume_enabled {
            settings.clear_resume();
        }
        Ok(settings)
    }
    pub fn save(&self, profile: Option<&Path>) -> Result<(), String> {
        if !self.valid() {
            return Err("Invalid settings data.".into());
        }
        let mut copy = self.clone();
        if !copy.resume_enabled {
            copy.clear_resume();
        }
        let bytes =
            serde_json::to_vec_pretty(&copy).map_err(|_| "Could not serialize settings.")?;
        if bytes.len() > MAX_SETTINGS_BYTES {
            return Err("Settings too large.".into());
        }
        let dir = profile_dir(profile).ok_or("Local settings directory unavailable.")?;
        verify_dir(&dir, true).map_err(|_| "Local settings directory unavailable.")?;
        let final_path = dir.join("settings.json");
        match fs::symlink_metadata(&final_path) {
            Ok(md) if !regular(&md) => return Err("Invalid settings destination.".into()),
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err("Settings destination unavailable.".into()),
        }
        let (temp, mut file) =
            create_temp(&dir).map_err(|_| "Could not create settings temporary file.")?;
        let result = (|| -> io::Result<()> {
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            // Revalidate the directory and target immediately before publishing.
            verify_dir(&dir, false)?;
            match fs::symlink_metadata(&final_path) {
                Ok(md) if !regular(&md) => {
                    return Err(io::Error::other("Invalid settings destination"))
                }
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
            let source = wide(temp.as_os_str());
            let destination = wide(final_path.as_os_str());
            let ok = unsafe {
                MoveFileExW(
                    source.as_ptr(),
                    destination.as_ptr(),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        })();
        // Only remove the exact uniquely-created temporary file on failure.
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result.map_err(|_| "Could not save settings atomically.".into())
    }
    pub fn resume_position(&self, path: &Path, duration: i64) -> Option<i64> {
        if !self.resume_enabled {
            return None;
        }
        self.resume_position_identity(&resume_identity(path)?, duration)
    }
    pub fn resume_position_identity(&self, identity: &str, duration: i64) -> Option<i64> {
        if !self.resume_enabled || duration <= MIN_RESUME_MS * 2 || !valid_resume_key(identity) {
            return None;
        }
        let position = self
            .resume
            .iter()
            .rev()
            .find(|e| e.key == identity)?
            .position;
        if position >= MIN_RESUME_MS && position <= duration.saturating_sub(MIN_RESUME_MS) {
            Some(position)
        } else {
            None
        }
    }
    pub fn remember(&mut self, path: &Path, position: i64, duration: i64) {
        if !self.resume_enabled {
            self.clear_resume();
            return;
        }
        if let Some(identity) = resume_identity(path) {
            self.remember_identity(&identity, position, duration);
        }
    }
    // A caller can retain this opaque identity from the file opened by the
    // decoder. A replacement at the same path cannot accidentally inherit the
    // earlier file's playback position when that player closes.
    pub fn remember_identity(&mut self, identity: &str, position: i64, duration: i64) {
        if !self.resume_enabled {
            self.clear_resume();
            return;
        }
        if duration <= 0 || !valid_resume_key(identity) {
            return;
        }
        self.resume.retain(|e| e.key != identity);
        if duration <= MIN_RESUME_MS * 2
            || position < MIN_RESUME_MS
            || position > duration.saturating_sub(MIN_RESUME_MS)
        {
            return;
        }
        if self.resume.len() >= MAX_RESUME {
            self.resume.remove(0);
        }
        self.resume.push(ResumeEntry {
            key: identity.to_owned(),
            position,
        });
    }
    pub fn forget_identity(&mut self, identity: &str) {
        if valid_resume_key(identity) {
            self.resume.retain(|e| e.key != identity);
        }
    }
    pub fn clear_resume(&mut self) {
        self.resume.clear();
    }
}

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}
fn profile_dir(profile: Option<&Path>) -> Option<PathBuf> {
    let dir = match profile {
        Some(p) => p.to_path_buf(),
        None => PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("PrismPlayer"),
    };
    local_components(&dir)?;
    Some(dir)
}
fn local_components(path: &Path) -> Option<(u8, Vec<&OsStr>)> {
    if path.as_os_str().encode_wide().count() > MAX_PATH_UNITS {
        return None;
    }
    let mut c = path.components();
    let drive = match c.next()? {
        Component::Prefix(prefix) => match prefix.kind() {
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => d,
            _ => return None,
        },
        _ => return None,
    };
    if !matches!(c.next(), Some(Component::RootDir)) {
        return None;
    }
    let mut names = Vec::new();
    for comp in c {
        let Component::Normal(name) = comp else {
            return None;
        };
        let text = name.to_str()?;
        if text.is_empty()
            || text.ends_with(['.', ' '])
            || text.chars().any(|c| {
                c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '/' | '\\')
            })
        {
            return None;
        }
        let stem = text.split('.').next()?.to_ascii_uppercase();
        if matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && (b'1'..=b'9').contains(&stem.as_bytes()[3])
        {
            return None;
        }
        names.push(name);
        if names.len() > MAX_COMPONENTS {
            return None;
        }
    }
    if names.is_empty() {
        return None;
    }
    // Only physical/local volumes. Never attempt metadata access to a mapped
    // remote path or an UNC/device namespace.
    let drive_root = [drive as u16, b':' as u16, b'\\' as u16, 0];
    let drive_type = unsafe { GetDriveTypeW(drive_root.as_ptr()) };
    if !matches!(drive_type, 2 | 3 | 5 | 6) {
        return None;
    }
    Some((drive, names))
}
fn regular(md: &Metadata) -> bool {
    md.is_file() && md.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
}
fn verify_dir(path: &Path, create: bool) -> io::Result<()> {
    let (_, names) = local_components(path).ok_or_else(|| io::Error::other("Nonlocal profile"))?;
    let mut comps = path.components();
    let prefix = comps
        .next()
        .ok_or_else(|| io::Error::other("Missing drive"))?;
    let root = comps
        .next()
        .ok_or_else(|| io::Error::other("Missing root"))?;
    let mut current = PathBuf::from(prefix.as_os_str());
    current.push(root.as_os_str());
    for name in names {
        current.push(name);
        if create {
            match fs::symlink_metadata(&current) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => match fs::create_dir(&current) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(e),
                },
                Ok(_) => {}
                Err(e) => return Err(e),
            }
        }
        let md = fs::symlink_metadata(&current)?;
        if !md.is_dir() || md.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::other("Redirected or invalid directory"));
        }
    }
    Ok(())
}
fn create_temp(dir: &Path) -> io::Result<(PathBuf, File)> {
    for _ in 0..8 {
        let t = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let n = TEMP_NONCE.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!(
            ".prism-settings-{}-{t:x}-{n:x}.tmp",
            std::process::id()
        ));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(&path)
        {
            Ok(f) => return Ok((path, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("Cannot create unique settings temp"))
}
fn sha256(bytes: &[u8]) -> Option<[u8; 32]> {
    let mut algorithm = std::ptr::null_mut();
    let size = u32::try_from(bytes.len()).ok()?;
    unsafe {
        if BCryptOpenAlgorithmProvider(&mut algorithm, BCRYPT_SHA256_ALGORITHM, std::ptr::null(), 0)
            < 0
        {
            return None;
        }
        let mut output = [0u8; 32];
        let ok = BCryptHash(
            algorithm,
            std::ptr::null(),
            0,
            bytes.as_ptr(),
            size,
            output.as_mut_ptr(),
            32,
        ) >= 0;
        BCryptCloseAlgorithmProvider(algorithm, 0);
        ok.then_some(output)
    }
}
pub fn resume_identity(path: &Path) -> Option<String> {
    local_components(path)?;
    if let Some(parent) = path.parent() {
        // Root-only parent is valid but has no directory names.
        if parent.components().count() > 2 {
            verify_dir(parent, false).ok()?;
        }
    }
    let first = fs::symlink_metadata(path).ok()?;
    if !regular(&first) {
        return None;
    }
    let canonical = fs::canonicalize(path).ok()?;
    local_components(&canonical)?;
    if let Some(parent) = canonical.parent() {
        if parent.components().count() > 2 {
            verify_dir(parent, false).ok()?;
        }
    }
    let md = fs::symlink_metadata(&canonical).ok()?;
    if !regular(&md) || first.len() != md.len() || first.last_write_time() != md.last_write_time() {
        return None;
    }
    let units: Vec<u16> = canonical.as_os_str().encode_wide().collect();
    let mut bytes = Vec::with_capacity(32 + units.len() * 2);
    bytes.extend_from_slice(b"PrismResume/v1\0");
    bytes.extend_from_slice(&(units.len() as u32).to_le_bytes());
    for unit in units {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes.extend_from_slice(&md.len().to_le_bytes());
    bytes.extend_from_slice(&md.last_write_time().to_le_bytes());
    let hash = sha256(&bytes)?;
    let mut hex = String::with_capacity(64);
    for b in hash {
        use std::fmt::Write as _;
        write!(hex, "{b:02x}").ok()?;
    }
    Some(hex)
}

// A bounded native menu editor. It updates a working copy only; closing or
// canceling the final menu never applies a partial keyboard configuration.
struct Menu(HMENU);
impl Menu {
    unsafe fn new() -> Option<Self> {
        let h = CreatePopupMenu();
        (h != 0).then(|| Self(h))
    }
    unsafe fn add(&self, id: u32, label: &str, enabled: bool) -> bool {
        let text: Vec<u16> = label
            .replace('&', "&&")
            .encode_utf16()
            .chain(Some(0))
            .collect();
        AppendMenuW(
            self.0,
            MF_STRING | if enabled { 0 } else { MF_GRAYED },
            id as usize,
            text.as_ptr(),
        ) != 0
    }
    unsafe fn separator(&self) -> bool {
        AppendMenuW(self.0, MF_SEPARATOR, 0, std::ptr::null()) != 0
    }
    unsafe fn submenu(&self, child: Menu, label: &str) -> bool {
        let text: Vec<u16> = label
            .replace('&', "&&")
            .encode_utf16()
            .chain(Some(0))
            .collect();
        if AppendMenuW(
            self.0,
            MF_POPUP | MF_STRING,
            child.0 as usize,
            text.as_ptr(),
        ) == 0
        {
            return false;
        }
        // Parent menu owns child after AppendMenuW succeeds.
        std::mem::forget(child);
        true
    }
    unsafe fn select(&self, hwnd: HWND) -> u32 {
        let mut pt = POINT { x: 0, y: 0 };
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut r) == 0 {
            return 0;
        }
        if GetCursorPos(&mut pt) == 0
            || pt.x < r.left
            || pt.x >= r.right
            || pt.y < r.top
            || pt.y >= r.bottom
        {
            pt.x = r.left + 20;
            pt.y = r.top + 35;
        }
        TrackPopupMenu(
            self.0,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            std::ptr::null(),
        ) as u32
    }
}
impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            DestroyMenu(self.0);
        }
    }
}
unsafe fn choose_chord(
    hwnd: HWND,
    bindings: &Bindings,
    action: ShortcutAction,
) -> Option<(u32, u8)> {
    let menu = Menu::new()?;
    if !menu.add(0, &format!("Choose modifier: {}", action.name()), false) || !menu.separator() {
        return None;
    }
    for (i, (_, name)) in MODIFIERS.iter().enumerate() {
        if !menu.add(i as u32 + 1, name, true) {
            return None;
        }
    }
    let selected = menu.select(hwnd);
    if selected == 0 || selected > MODIFIERS.len() as u32 {
        return None;
    }
    let modifiers = MODIFIERS[(selected - 1) as usize].0;
    drop(menu);
    let menu = Menu::new()?;
    if !menu.add(0, &format!("Choose key: {}", action.name()), false) || !menu.separator() {
        return None;
    }
    let groups = [
        ("Letters", (b'A' as u32..=b'Z' as u32).collect::<Vec<_>>()),
        ("Numbers", (b'0' as u32..=b'9' as u32).collect()),
        ("Function keys", (VK_F1 as u32..=VK_F12 as u32).collect()),
        (
            "Space and arrows",
            vec![
                VK_SPACE as u32,
                VK_LEFT as u32,
                VK_RIGHT as u32,
                VK_UP as u32,
                VK_DOWN as u32,
            ],
        ),
    ];
    for (group, keys) in groups {
        let child = Menu::new()?;
        for key in keys {
            let enabled = bindings.free(action, key, modifiers);
            let name = if enabled {
                chord_label(key, modifiers)
            } else {
                format!("{} (unavailable)", chord_label(key, modifiers))
            };
            if !child.add(key + 100, &name, enabled) {
                return None;
            }
        }
        if !menu.submenu(child, group) {
            return None;
        }
    }
    let key = menu.select(hwnd).checked_sub(100)?;
    bindings
        .free(action, key, modifiers)
        .then_some((key, modifiers))
}
pub unsafe fn edit_shortcuts(hwnd: HWND, bindings: &Bindings) -> Option<Bindings> {
    let mut working = bindings.clone();
    if !working.valid() {
        working = Bindings::default();
    }
    loop {
        let menu = Menu::new()?;
        if !menu.add(0, "Keyboard shortcuts", false) || !menu.separator() {
            return None;
        }
        for (i, action) in ACTIONS.iter().copied().enumerate() {
            let label = format!("{}    {}", action.name(), working.label(action));
            if !menu.add(100 + i as u32, &label, true) {
                return None;
            }
        }
        if !menu.separator()
            || !menu.add(1, "Restore defaults", true)
            || !menu.add(2, "Apply changes", working != *bindings)
            || !menu.add(3, "Cancel", true)
        {
            return None;
        }
        let command = menu.select(hwnd);
        drop(menu);
        match command {
            0 | 3 => return None,
            1 => working = Bindings::default(),
            2 => return (working.valid() && working != *bindings).then_some(working),
            c if c >= 100 && (c - 100) < ACTIONS.len() as u32 => {
                let action = ACTIONS[(c - 100) as usize];
                if let Some((key, m)) = choose_chord(hwnd, &working, action) {
                    let _ = working.set(
                        action,
                        key,
                        m & MOD_CTRL != 0,
                        m & MOD_SHIFT != 0,
                        m & MOD_ALT != 0,
                    );
                }
            }
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let n = TEMP_NONCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("prism-settings-fixture-{}-{n}", std::process::id()));
            fs::create_dir(&path).expect("fresh synthetic directory");
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            // Exact known synthetic files only; never recursively delete user paths.
            for name in ["settings.json", "fictional-test.wav", "changed-test.wav"] {
                let _ = fs::remove_file(self.0.join(name));
            }
            let _ = fs::remove_dir(&self.0);
        }
    }
    #[test]
    fn default_shortcuts_and_conflicts() {
        use ShortcutAction::*;
        let mut b = Bindings::default();
        assert!(b.valid());
        assert_eq!(
            b.resolve(VK_RIGHT as u32, true, false, false),
            Some(FrameStep)
        );
        assert_eq!(
            b.resolve(VK_RIGHT as u32, false, false, false),
            Some(SeekForward)
        );
        assert_eq!(
            b.resolve(b'F' as u32, false, false, false),
            Some(Fullscreen)
        );
        assert_eq!(
            b.resolve(VK_APPS as u32, false, false, false),
            Some(Settings)
        );
        assert_eq!(b.resolve(VK_TAB as u32, false, false, false), None);
        assert!(b.set(Stop, b'M' as u32, false, false, false).is_err());
        assert!(b.set(Stop, VK_F4 as u32, false, false, true).is_err());
        assert!(b.set(Stop, VK_ESCAPE as u32, false, false, false).is_err());
        b.set(Mute, b'Q' as u32, true, true, false).unwrap();
        assert_eq!(b.resolve(b'Q' as u32, true, true, false), Some(Mute));
        assert_eq!(b.resolve(b'M' as u32, false, false, false), None);
        assert_eq!(b.label(Mute), "Ctrl+Shift+Q");
    }
    #[test]
    fn fullscreen_alias_not_sticky_and_custom_chords_exact() {
        use ShortcutAction::*;
        let mut b = Bindings::default();
        b.set(Fullscreen, b'G' as u32, false, false, false).unwrap();
        assert_eq!(b.resolve(b'F' as u32, false, false, false), None);
        assert_eq!(b.resolve(VK_F11 as u32, false, false, false), None);
        assert_eq!(
            b.resolve(b'G' as u32, false, false, false),
            Some(Fullscreen)
        );
        b.set(Fullscreen, VK_F11 as u32, false, false, false)
            .unwrap();
        b.set(Mute, b'F' as u32, false, false, false).unwrap();
        assert_eq!(b.resolve(b'F' as u32, false, false, false), Some(Mute));
        assert_eq!(b.label(Fullscreen), "F11");
        assert_eq!(b.resolve(b'F' as u32, false, true, false), None);
    }
    #[test]
    fn sha256_known_vector() {
        let actual = sha256(b"abc").unwrap();
        let expected = [
            0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae,
            0x22, 0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61,
            0xf2, 0x00, 0x15, 0xad,
        ];
        assert_eq!(actual, expected);
    }
    #[test]
    fn bounded_atomic_round_trip_and_resume_identity() {
        let fixture = Fixture::new();
        let media = fixture.0.join("fictional-test.wav");
        fs::write(&media, b"synthetic fixture only").unwrap();
        let mut s = Settings::default();
        s.light_theme = true;
        s.accent = 0x123456;
        s.shortcuts
            .set(ShortcutAction::Mute, b'Q' as u32, true, true, false)
            .unwrap();
        s.remember(&media, 2345, 10_000);
        assert_eq!(s.resume_position(&media, 10_000), Some(2345));
        s.save(Some(&fixture.0)).unwrap();
        let bytes = fs::read(fixture.0.join("settings.json")).unwrap();
        let string = String::from_utf8(bytes).unwrap();
        assert!(
            !string.contains("fictional-test")
                && !string.contains(".wav")
                && !string.contains("duration")
        );
        let mut restored = Settings::load(Some(&fixture.0));
        assert_eq!(restored, s);
        assert_eq!(restored.resume_position(&media, 10_000), Some(2345));
        // A modified file has a new opaque identity.
        fs::write(&media, b"different synthetic fixture bytes").unwrap();
        assert_eq!(restored.resume_position(&media, 10_000), None);
        restored.remember(&media, 3210, 10_000);
        restored.resume_enabled = false;
        restored.save(Some(&fixture.0)).unwrap();
        let off = Settings::load(Some(&fixture.0));
        assert!(!off.resume_enabled && off.resume.is_empty());
    }
    #[test]
    fn invalid_or_oversized_settings_fall_back() {
        let fixture = Fixture::new();
        let p = fixture.0.join("settings.json");
        assert_eq!(Settings::load(Some(&fixture.0)), Settings::default());
        let mut safe = Settings::default();
        safe.resume_enabled = false;
        fs::write(&p, b"{\"schema\":999,\"light_theme\":true}").unwrap();
        assert_eq!(Settings::load(Some(&fixture.0)), safe.clone());
        fs::write(&p, b"{\"light_theme\":true,\"unknown\":1}").unwrap();
        assert_eq!(Settings::load(Some(&fixture.0)), safe.clone());
        fs::write(&p, vec![b' '; MAX_SETTINGS_BYTES + 1]).unwrap();
        assert_eq!(Settings::load(Some(&fixture.0)), safe);
    }
    #[test]
    fn stable_identity_never_applies_old_position_to_replaced_path() {
        let fixture = Fixture::new();
        let media = fixture.0.join("fictional-test.wav");
        fs::write(&media, b"old synthetic content").unwrap();
        let old = resume_identity(&media).unwrap();
        fs::write(&media, b"new synthetic file has different size").unwrap();
        let new = resume_identity(&media).unwrap();
        assert_ne!(old, new);
        let mut settings = Settings::default();
        settings.remember_identity(&old, 3200, 10000);
        assert_eq!(settings.resume_position_identity(&old, 10000), Some(3200));
        assert_eq!(settings.resume_position(&media, 10000), None);
        settings.remember_identity(&new, 4600, 10000);
        settings.forget_identity(&old);
        assert_eq!(settings.resume_position_identity(&old, 10000), None);
        assert_eq!(settings.resume_position(&media, 10000), Some(4600));
        settings.remember_identity("bad key", 1000, 10000);
        assert_eq!(settings.resume.len(), 1);
    }
    #[test]
    fn only_explicit_bare_native_key_remap_overrides_focus() {
        let mut bindings = Bindings::default();
        assert!(!bindings.overrides_native_key(VK_SPACE as u32));
        assert!(!bindings.overrides_native_key(VK_LEFT as u32));
        bindings
            .set(ShortcutAction::SeekBack, b'J' as u32, false, false, false)
            .unwrap();
        assert!(!bindings.overrides_native_key(VK_LEFT as u32));
        bindings
            .set(ShortcutAction::Mute, VK_LEFT as u32, false, false, false)
            .unwrap();
        assert!(bindings.overrides_native_key(VK_LEFT as u32));
        assert!(!bindings.overrides_native_key(b'J' as u32));
    }
    #[test]
    fn resume_cap_and_nonlocal_no_probe() {
        let mut s = Settings::default();
        assert!(resume_identity(Path::new(r"\\server\share\never-open.wav")).is_none());
        assert!(resume_identity(Path::new(r"\\.\NUL")).is_none());
        assert!(resume_identity(Path::new(r"C:\file:alternate")).is_none());
        assert!(resume_identity(Path::new("relative.wav")).is_none());
        let fixture = Fixture::new();
        let media = fixture.0.join("fictional-test.wav");
        fs::write(&media, b"local synthetic").unwrap();
        for i in 0..MAX_RESUME {
            s.resume.push(ResumeEntry {
                key: format!("{i:064x}"),
                position: 2345,
            });
        }
        s.remember(&media, 1234, 10000);
        assert_eq!(s.resume.len(), MAX_RESUME);
        assert!(!s.resume.iter().any(|e| e.key == format!("{:064x}", 0)));
        assert_eq!(s.resume_position(&media, 10000), Some(1234));
        s.remember(&media, 9500, 10000);
        assert_eq!(s.resume_position(&media, 10000), None);
        s.clear_resume();
        assert!(s.resume.is_empty());
    }
}

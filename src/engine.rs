//! Small LibVLC 3.x binding for Windows. Prism uses the official VLC installation,
//! not a child VLC UI and not a downloaded/bundled codec runtime.
//! All engine methods are intended for the owning UI thread.

use std::os::windows::ffi::OsStrExt;
use std::{
    cell::Cell,
    ffi::{c_char, c_void, CStr, CString},
    fs,
    io::Read,
    path::{Component, Path, PathBuf, Prefix},
    ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{FreeLibrary, HMODULE, HWND},
    Storage::FileSystem::GetDriveTypeW,
    System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        LOAD_LIBRARY_SEARCH_SYSTEM32,
    },
};

const VLC_DLL: &str = r"C:\Program Files\VideoLAN\VLC\libvlc.dll";
type Handle = *mut c_void;
#[repr(C)]
struct TrackDescription {
    id: i32,
    name: *mut c_char,
    next: *mut TrackDescription,
}
struct Library(HMODULE);
impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0);
        }
    }
}

macro_rules! api {
    ($($field:ident : $ty:ty => $export:literal),+ $(,)?) => {
        struct Api { $($field: $ty),+ }
        impl Api {
            fn load(lib: &Library) -> Result<Self, String> {
                unsafe {
                    Ok(Self {
                        $($field: {
                            let name = concat!($export, "\0");
                            let function = GetProcAddress(lib.0, name.as_ptr())
                                .ok_or_else(|| format!("VLC is missing required export {}", $export))?;
                            std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(function)
                        }),+
                    })
                }
            }
        }
    };
}
api! {
    new: unsafe extern "C" fn(i32, *const *const c_char) -> Handle => "libvlc_new",
    release: unsafe extern "C" fn(Handle) -> () => "libvlc_release",
    get_version: unsafe extern "C" fn() -> *const c_char => "libvlc_get_version",
    player_new: unsafe extern "C" fn(Handle) -> Handle => "libvlc_media_player_new",
    player_release: unsafe extern "C" fn(Handle) -> () => "libvlc_media_player_release",
    set_hwnd: unsafe extern "C" fn(Handle, *mut c_void) -> () => "libvlc_media_player_set_hwnd",
    key_input: unsafe extern "C" fn(Handle, u32) -> () => "libvlc_video_set_key_input",
    mouse_input: unsafe extern "C" fn(Handle, u32) -> () => "libvlc_video_set_mouse_input",
    media_new: unsafe extern "C" fn(Handle, *const c_char) -> Handle => "libvlc_media_new_path",
    media_release: unsafe extern "C" fn(Handle) -> () => "libvlc_media_release",
    // The getter returns a retained reference in the VLC 3.0 implementation.
    get_media: unsafe extern "C" fn(Handle) -> Handle => "libvlc_media_player_get_media",
    get_meta: unsafe extern "C" fn(Handle, i32) -> *mut c_char => "libvlc_media_get_meta",
    free: unsafe extern "C" fn(*mut c_void) -> () => "libvlc_free",
    set_media: unsafe extern "C" fn(Handle, Handle) -> () => "libvlc_media_player_set_media",
    play: unsafe extern "C" fn(Handle) -> i32 => "libvlc_media_player_play",
    pause: unsafe extern "C" fn(Handle, i32) -> () => "libvlc_media_player_set_pause",
    stop: unsafe extern "C" fn(Handle) -> () => "libvlc_media_player_stop",
    state: unsafe extern "C" fn(Handle) -> i32 => "libvlc_media_player_get_state",
    time: unsafe extern "C" fn(Handle) -> i64 => "libvlc_media_player_get_time",
    duration: unsafe extern "C" fn(Handle) -> i64 => "libvlc_media_player_get_length",
    seekable: unsafe extern "C" fn(Handle) -> i32 => "libvlc_media_player_is_seekable",
    seek: unsafe extern "C" fn(Handle, i64) -> () => "libvlc_media_player_set_time",
    rate: unsafe extern "C" fn(Handle) -> f32 => "libvlc_media_player_get_rate",
    set_rate: unsafe extern "C" fn(Handle, f32) -> i32 => "libvlc_media_player_set_rate",
    volume: unsafe extern "C" fn(Handle) -> i32 => "libvlc_audio_get_volume",
    set_volume: unsafe extern "C" fn(Handle, i32) -> i32 => "libvlc_audio_set_volume",
    muted: unsafe extern "C" fn(Handle) -> i32 => "libvlc_audio_get_mute",
    set_mute: unsafe extern "C" fn(Handle, i32) -> () => "libvlc_audio_set_mute",
    audio_tracks: unsafe extern "C" fn(Handle) -> *mut TrackDescription => "libvlc_audio_get_track_description",
    subtitle_tracks: unsafe extern "C" fn(Handle) -> *mut TrackDescription => "libvlc_video_get_spu_description",
    audio_track: unsafe extern "C" fn(Handle) -> i32 => "libvlc_audio_get_track",
    subtitle_track: unsafe extern "C" fn(Handle) -> i32 => "libvlc_video_get_spu",
    set_audio_track: unsafe extern "C" fn(Handle, i32) -> i32 => "libvlc_audio_set_track",
    audio_delay: unsafe extern "C" fn(Handle) -> i64 => "libvlc_audio_get_delay",
    set_audio_delay: unsafe extern "C" fn(Handle, i64) -> i32 => "libvlc_audio_set_delay",
    subtitle_delay: unsafe extern "C" fn(Handle) -> i64 => "libvlc_video_get_spu_delay",
    set_subtitle_delay: unsafe extern "C" fn(Handle, i64) -> i32 => "libvlc_video_set_spu_delay",
    next_frame: unsafe extern "C" fn(Handle) -> () => "libvlc_media_player_next_frame",
    video_size: unsafe extern "C" fn(Handle, u32, *mut u32, *mut u32) -> i32 => "libvlc_video_get_size",
    aspect_ratio: unsafe extern "C" fn(Handle) -> *mut c_char => "libvlc_video_get_aspect_ratio",
    set_aspect_ratio: unsafe extern "C" fn(Handle, *const c_char) -> () => "libvlc_video_set_aspect_ratio",
    crop_geometry: unsafe extern "C" fn(Handle) -> *mut c_char => "libvlc_video_get_crop_geometry",
    set_crop_geometry: unsafe extern "C" fn(Handle, *const c_char) -> () => "libvlc_video_set_crop_geometry",
    zoom_scale: unsafe extern "C" fn(Handle) -> f32 => "libvlc_video_get_scale",
    set_zoom_scale: unsafe extern "C" fn(Handle, f32) -> () => "libvlc_video_set_scale",
    set_subtitle_track: unsafe extern "C" fn(Handle, i32) -> i32 => "libvlc_video_set_spu",
    tracks_release: unsafe extern "C" fn(*mut TrackDescription) -> () => "libvlc_track_description_list_release",
    add_slave: unsafe extern "C" fn(Handle, i32, *const c_char, bool) -> i32 => "libvlc_media_player_add_slave",
    has_vout: unsafe extern "C" fn(Handle) -> u32 => "libvlc_media_player_has_vout",
    equalizer_count: unsafe extern "C" fn() -> u32 => "libvlc_audio_equalizer_get_preset_count",
    equalizer_name: unsafe extern "C" fn(u32) -> *const c_char => "libvlc_audio_equalizer_get_preset_name",
    equalizer_new: unsafe extern "C" fn(u32) -> Handle => "libvlc_audio_equalizer_new_from_preset",
    equalizer_release: unsafe extern "C" fn(Handle) -> () => "libvlc_audio_equalizer_release",
    equalizer_set: unsafe extern "C" fn(Handle, Handle) -> i32 => "libvlc_media_player_set_equalizer",
}

/// VLC 3-state codes: 0 idle, 1 opening, 2 buffering, 3 playing,
/// 4 paused, 5 stopped, 6 ended, 7 error. Time units are milliseconds.
#[derive(Clone, Copy, Debug)]
pub struct Status {
    pub time: i64,
    pub duration: i64,
    pub state: i32,
    pub seekable: bool,
    pub volume: i32,
    pub muted: bool,
    pub rate: f32,
}
impl Default for Status {
    fn default() -> Self {
        Self {
            time: 0,
            duration: 0,
            state: 0,
            seekable: false,
            volume: 100,
            muted: false,
            rate: 1.0,
        }
    }
}

/// Local tags reported by the currently playing media's demuxer. Title can be
/// the VLC file-name fallback; unavailable tags remain empty.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Metadata {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
}

/// An explicit user/player audio request awaiting the newly active output.
/// LibVLC 3 can expose the previous output value until a new track starts.
#[derive(Clone, Copy)]
struct PendingAudio {
    volume: bool,
    mute: bool,
    wait_until: Instant,
    active_until: Option<Instant>,
    next_poll: Instant,
    matched: bool,
}
impl PendingAudio {
    fn expired(&self, now: Instant) -> bool {
        now >= self.wait_until || self.active_until.is_some_and(|until| now >= until)
    }
}

pub struct Engine {
    // Drop explicitly releases player and instance before unloading this library.
    _library: Library,
    api: Api,
    instance: Handle,
    player: Handle,
    opened: bool,
    volume: i32,
    muted: bool,
    // UI thread only; status polls reconcile explicitly pending requests
    // without continuously overriding independent audio mixer changes.
    pending_audio: Cell<Option<PendingAudio>>,
    rate: f32,
    version: String,
}

fn local_disk(path: &Path) -> bool {
    let drive = match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => letter,
            _ => return false,
        },
        _ => return false,
    };
    if !path.is_absolute() {
        return false;
    }
    let root = [drive as u16, b':' as u16, b'\\' as u16, 0];
    // Removable, fixed, optical, and RAM disks. Remote/unknown drives are not
    // selected implicitly and UNC inputs are rejected before metadata reads.
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6)
}
fn local_file(path: &Path) -> Result<PathBuf, String> {
    let full = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()
            .map_err(|e| e.to_string())?
            .join(path)
    };
    if !local_disk(&full) {
        return Err("Choose a media file on a local disk.".into());
    }
    let canonical =
        fs::canonicalize(&full).map_err(|e| format!("Cannot open the local file: {e}"))?;
    if !local_disk(&canonical) || !canonical.is_file() {
        return Err("The selected item is not a regular local file.".into());
    }
    // Windows canonicalization normally yields \\?\C:\...; LibVLC expects the
    // ordinary drive-qualified path. Do not silently drop non-drive prefixes.
    let s = canonical
        .to_str()
        .ok_or("This file name contains unsupported Unicode.")?;
    let normal = s.strip_prefix(r"\\?\").unwrap_or(s);
    if normal.encode_utf16().count() >= 260
        || normal.split(['\\', '/']).any(|c| c.ends_with(['.', ' ']))
    {
        return Err("This file uses a long or unusual Windows path. Move it to a shorter, ordinary local path first.".into());
    }
    if normal.as_bytes().iter().skip(2).any(|&b| b == b':') {
        return Err("Alternate file streams are not supported.".into());
    }
    Ok(PathBuf::from(normal))
}
fn path_string(path: &Path) -> Result<CString, String> {
    CString::new(
        path.to_str()
            .ok_or("This file name contains unsupported Unicode.")?,
    )
    .map_err(|_| "Invalid file name.".into())
}
fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}
fn reject_playlist(path: &Path) -> Result<(), String> {
    // The app owns playlist parsing. Never give raw playlist manifests or URL
    // shortcut files to VLC as media. Also check obvious renamed manifests.
    if matches!(
        extension(path).as_str(),
        "m3u"
            | "m3u8"
            | "pls"
            | "xspf"
            | "asx"
            | "wpl"
            | "b4s"
            | "smil"
            | "ram"
            | "strm"
            | "url"
            | "lnk"
            | "html"
            | "htm"
            | "xml"
            | "rss"
            | "mpd"
    ) {
        return Err("Open individual media files or use Prism's local playlist importer.".into());
    }
    let mut file = fs::File::open(path).map_err(|e| format!("Cannot read selected file: {e}"))?;
    let mut prefix = [0u8; 4096];
    let len = file
        .read(&mut prefix)
        .map_err(|e| format!("Cannot read selected file: {e}"))?;
    let s = String::from_utf8_lossy(&prefix[..len]);
    let first = s
        .trim_start_matches('\u{feff}')
        .trim_start()
        .to_ascii_lowercase();
    if first.starts_with("#extm3u")
        || first.starts_with("[playlist]")
        || first.starts_with("[internetshortcut]")
        || first.starts_with("<asx")
        || first.starts_with("<smil")
        || first.starts_with("<playlist")
        || first.starts_with("<mpd")
        || first.starts_with("<?xml")
    {
        return Err(
            "The selected file looks like a playlist or reference, not standalone media.".into(),
        );
    }
    Ok(())
}
fn local_uri(path: &Path) -> Result<CString, String> {
    let s = path.to_str().ok_or("Unsupported file name.")?;
    let mut uri = String::from("file:///");
    const HEX: &[u8] = b"0123456789ABCDEF";
    for b in s.bytes() {
        match b {
            b'\\' | b'/' => uri.push('/'),
            b':' | b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                uri.push(b as char)
            }
            _ => {
                uri.push('%');
                uri.push(HEX[(b >> 4) as usize] as char);
                uri.push(HEX[(b & 15) as usize] as char);
            }
        }
    }
    CString::new(uri).map_err(|_| "Invalid file URI.".into())
}

/// Copy a bounded amount of a native, NUL-terminated UTF-8 string. Native
/// callers guarantee that the pointer is valid until its first NUL. Strip
/// controls and bidi overrides, collapse whitespace, and cap visual length.
/// Strings are plain text only, not commands, markup, paths, or URLs.
unsafe fn bounded_native_text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    const MAX_BYTES: usize = 2048;
    const MAX_CHARS: usize = 256;
    let mut len = 0;
    while len < MAX_BYTES && unsafe { *p.add(len) } != 0 {
        len += 1;
    }
    let bytes = unsafe { std::slice::from_raw_parts(p.cast::<u8>(), len) };
    let decoded = String::from_utf8_lossy(bytes);
    let mut out = String::new();
    let mut count = 0usize;
    let mut space = false;
    for ch in decoded.chars() {
        if count == MAX_CHARS {
            break;
        }
        if ch.is_whitespace() {
            space = !out.is_empty();
            continue;
        }
        if ch.is_control()
            || matches!(ch, '\u{061c}' | '\u{200e}' | '\u{200f}' |
                '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
        {
            continue;
        }
        if space {
            // Reserve room for the character after the pending separator.
            if count + 1 == MAX_CHARS {
                break;
            }
            out.push(' ');
            count += 1;
            space = false;
        }
        out.push(ch);
        count += 1;
    }
    out
}

/// Normalize track labels as carefully as metadata: bounded copy, control and
/// bidi formatting removed, and a readable fallback for missing/empty names.
unsafe fn track_label(id: i32, name: *const c_char) -> String {
    let label = unsafe { bounded_native_text(name) };
    if label.is_empty() {
        format!("Track {id}")
    } else {
        label
    }
}

/// Bound UI sync adjustments, and convert the public millisecond unit to
/// the microsecond unit used by VLC 3 audio/subtitle delay functions.
fn delay_us(ms: i64) -> Result<i64, String> {
    if !(-60_000..=60_000).contains(&ms) {
        return Err("Sync delay must be between -60 and +60 seconds.".into());
    }
    Ok(ms * 1_000)
}

/// Only known integer display aspect ratios. No arbitrary VLC options,
/// explicit pixel crop rectangles, or untrusted strings enter the engine.
fn display_ratio(value: Option<&str>) -> Result<Option<CString>, String> {
    match value {
        None => Ok(None),
        Some(
            r @ ("1:1" | "4:3" | "5:4" | "16:9" | "16:10" | "21:9" | "221:100" | "235:100"
            | "239:100"),
        ) => CString::new(r)
            .map(Some)
            .map_err(|_| "Invalid display ratio.".into()),
        Some(_) => Err("Choose one of the supported display ratios or Default.".into()),
    }
}

fn display_scale(scale: f32) -> Result<f32, String> {
    if matches!(scale, 0.0 | 1.0 | 1.25 | 1.5 | 2.0) {
        Ok(scale)
    } else {
        Err("Choose Fit, 100%, 125%, 150% or 200% video scale.".into())
    }
}

impl Engine {
    pub fn new(hwnd: HWND) -> Result<Self, String> {
        let path = Path::new(VLC_DLL);
        if !path.is_file() {
            return Err("VLC's 64-bit playback engine was not found. Install official VLC 3.x in Program Files.".into());
        }
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let raw = unsafe {
            LoadLibraryExW(
                wide.as_ptr(),
                0,
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        if raw == 0 {
            return Err(format!(
                "Cannot load installed VLC engine: {}",
                std::io::Error::last_os_error()
            ));
        }
        let library = Library(raw);
        let api = Api::load(&library)?;
        let version = unsafe {
            let p = (api.get_version)();
            if p.is_null() {
                return Err("Unable to identify installed VLC engine.".into());
            }
            CStr::from_ptr(p).to_string_lossy().into_owned()
        };
        if !version.starts_with("3.") {
            return Err(format!(
                "VLC version {version} is not compatible with this build. Use VLC 3.x."
            ));
        }
        // Independent local playback options: don't load VLC's normal UI
        // preferences, don't fetch network metadata or automatically attach
        // subtitles, and don't draw VLC's own media title/volume overlays.
        // This is not an OS network sandbox for arbitrary third-party media.
        let args = [
            b"--ignore-config\0".as_ptr().cast::<c_char>(),
            b"--no-metadata-network-access\0".as_ptr().cast::<c_char>(),
            b"--no-video-title-show\0".as_ptr().cast::<c_char>(),
            b"--no-osd\0".as_ptr().cast::<c_char>(),
            b"--no-sub-autodetect-file\0".as_ptr().cast::<c_char>(),
        ];
        let instance = unsafe { (api.new)(args.len() as i32, args.as_ptr()) };
        if instance.is_null() {
            return Err("VLC's playback engine could not initialize.".into());
        }
        let player = unsafe { (api.player_new)(instance) };
        if player.is_null() {
            unsafe {
                (api.release)(instance);
            }
            return Err("VLC's playback engine could not create a player.".into());
        }
        unsafe {
            (api.set_hwnd)(player, hwnd as *mut c_void);
            (api.key_input)(player, 0);
            (api.mouse_input)(player, 0);
        }
        let mut engine = Self {
            _library: library,
            api,
            instance,
            player,
            opened: false,
            volume: 100,
            muted: false,
            pending_audio: Cell::new(None),
            rate: 1.0,
            version,
        };
        engine.set_volume(100);
        Ok(engine)
    }
    pub fn version(&self) -> &str {
        &self.version
    }
    pub fn open(&mut self, path: &Path) -> Result<(), String> {
        let selected = local_file(path)?;
        reject_playlist(&selected)?;
        let name = path_string(&selected)?;
        unsafe {
            let media = (self.api.media_new)(self.instance, name.as_ptr());
            if media.is_null() {
                return Err("The playback engine could not read this media.".into());
            }
            (self.api.stop)(self.player);
            // VLC retains the player-level video settings for future inputs.
            // Reset them deliberately here so the next file never inherits
            // crop/aspect/scale accidentally. Sync offsets are input-level
            // values and start at zero on the replacement input.
            (self.api.set_aspect_ratio)(self.player, ptr::null());
            (self.api.set_crop_geometry)(self.player, ptr::null());
            (self.api.set_zoom_scale)(self.player, 0.0);
            (self.api.set_media)(self.player, media);
            (self.api.media_release)(media);
            self.opened = true;
            // Best-effort application before and immediately after play is
            // useful, but the new output may restore its previous values.
            self.request_audio(true, true);
            if (self.api.play)(self.player) != 0 {
                (self.api.set_media)(self.player, ptr::null_mut());
                self.opened = false;
                self.pending_audio.set(None);
                return Err("The playback engine could not start this file.".into());
            }
            (self.api.set_rate)(self.player, self.rate);
            self.request_audio(true, true);
        }
        Ok(())
    }
    pub fn toggle_pause(&mut self) {
        if !self.opened {
            return;
        }
        unsafe {
            match (self.api.state)(self.player) {
                1 | 2 | 3 => (self.api.pause)(self.player, 1),
                4 => (self.api.pause)(self.player, 0),
                0 | 5 | 6 | 7 => {
                    self.request_audio(true, true);
                    if (self.api.play)(self.player) == 0 {
                        (self.api.set_rate)(self.player, self.rate);
                        self.request_audio(true, true);
                    } else {
                        self.pending_audio.set(None);
                    }
                }
                _ => {}
            }
        }
    }
    pub fn stop(&mut self) {
        self.pending_audio.set(None);
        if self.opened {
            unsafe {
                (self.api.stop)(self.player);
            }
        }
    }
    pub fn seek(&mut self, ms: i64) {
        if !self.opened {
            return;
        }
        unsafe {
            let duration = (self.api.duration)(self.player);
            if (self.api.seekable)(self.player) != 0 && duration > 0 {
                (self.api.seek)(self.player, ms.clamp(0, duration));
            }
        }
    }
    fn apply_audio(&self, volume: bool, mute: bool) {
        unsafe {
            // When requesting mute, do that before any volume increase. When
            // unmuting, set the requested volume first if it was also pending.
            if mute && self.muted {
                (self.api.set_mute)(self.player, 1);
            }
            if volume {
                (self.api.set_volume)(self.player, self.volume);
            }
            if mute && !self.muted {
                (self.api.set_mute)(self.player, 0);
            }
        }
    }

    fn request_audio(&self, volume: bool, mute: bool) {
        let now = Instant::now();
        let previous = self
            .pending_audio
            .get()
            .filter(|pending| !pending.expired(now));
        let volume = volume || previous.is_some_and(|pending| pending.volume);
        let mute = mute || previous.is_some_and(|pending| pending.mute);
        self.pending_audio.set(Some(PendingAudio {
            volume,
            mute,
            // Allow time for a slow demuxer to initialize, but never leave a
            // latent request attached indefinitely to media with no audio.
            wait_until: now + Duration::from_secs(15),
            active_until: None,
            next_poll: now,
            matched: false,
        }));
        self.apply_audio(volume, mute);
    }

    /// LibVLC's volume setter/mute request may be lost before the new audio
    /// output is active. Reconcile only explicit pending fields, at most
    /// once per 100ms and for three seconds after a real output is observed.
    /// Two matching native readings complete the request; later independent
    /// mixer changes are left untouched. Report actual native readings in
    /// Status, not a fictional successful application.
    fn reconcile_audio(&self, state: i32, volume: i32, muted: i32) {
        let Some(mut pending) = self.pending_audio.get() else {
            return;
        };
        let now = Instant::now();
        if pending.expired(now) || matches!(state, 6 | 7) {
            self.pending_audio.set(None);
            return;
        }
        if !matches!(state, 3 | 4) || now < pending.next_poll {
            return;
        }
        pending.next_poll = now + Duration::from_millis(100);
        if unsafe { (self.api.audio_track)(self.player) } < 0 || volume < 0 || muted < 0 {
            self.pending_audio.set(Some(pending));
            return;
        }
        if pending.active_until.is_none() {
            pending.active_until = Some(now + Duration::from_secs(3));
        }
        let volume_wrong = pending.volume && volume != self.volume;
        let mute_wrong = pending.mute && (muted != 0) != self.muted;
        if !volume_wrong && !mute_wrong {
            if pending.matched {
                self.pending_audio.set(None);
                return;
            }
            pending.matched = true;
        } else {
            // Reapply both still-pending fields in the safe mute/volume order.
            // LibVLC setter effects may be asynchronous.
            pending.matched = false;
            self.apply_audio(pending.volume, pending.mute);
        }
        self.pending_audio.set(Some(pending));
    }

    pub fn set_volume(&mut self, volume: i32) {
        self.volume = volume.clamp(0, 100);
        self.request_audio(true, false);
    }
    pub fn set_mute(&mut self, mute: bool) {
        self.muted = mute;
        self.request_audio(false, true);
    }
    pub fn set_rate(&mut self, rate: f32) {
        if rate.is_finite() {
            self.rate = rate.clamp(0.25, 4.0);
            unsafe {
                (self.api.set_rate)(self.player, self.rate);
            }
        }
    }
    pub fn status(&self) -> Status {
        unsafe {
            let state = (self.api.state)(self.player);
            let vol = (self.api.volume)(self.player);
            let muted = (self.api.muted)(self.player);
            let rate = (self.api.rate)(self.player);
            self.reconcile_audio(state, vol, muted);
            Status {
                time: (self.api.time)(self.player).max(0),
                duration: (self.api.duration)(self.player).max(0),
                state,
                seekable: (self.api.seekable)(self.player) != 0,
                volume: if vol < 0 {
                    self.volume
                } else {
                    vol.clamp(0, 100)
                },
                muted: if muted < 0 { self.muted } else { muted != 0 },
                rate: if rate.is_finite() && rate > 0.0 {
                    rate
                } else {
                    self.rate
                },
            }
        }
    }
    fn tracks(
        &self,
        get: unsafe extern "C" fn(Handle) -> *mut TrackDescription,
    ) -> Vec<(i32, String)> {
        let mut result = Vec::new();
        unsafe {
            let head = get(self.player);
            let mut item = head;
            // Each list belongs to LibVLC. Copy names before release; a cap
            // avoids filling the UI with unbounded track menus.
            while !item.is_null() && result.len() < 256 {
                let t = &*item;
                let label = track_label(t.id, t.name);
                result.push((t.id, label));
                item = t.next;
            }
            if !head.is_null() {
                (self.api.tracks_release)(head);
            }
        }
        result
    }
    pub fn audio_tracks(&self) -> Vec<(i32, String)> {
        self.tracks(self.api.audio_tracks)
    }
    pub fn subtitle_tracks(&self) -> Vec<(i32, String)> {
        self.tracks(self.api.subtitle_tracks)
    }
    pub fn audio_track(&self) -> i32 {
        unsafe { (self.api.audio_track)(self.player) }
    }
    pub fn subtitle_track(&self) -> i32 {
        unsafe { (self.api.subtitle_track)(self.player) }
    }
    pub fn set_audio_track(&mut self, id: i32) -> bool {
        let ok = unsafe { (self.api.set_audio_track)(self.player, id) == 0 };
        if ok {
            // A new selected audio stream may recreate the underlying output.
            if id >= 0 {
                self.request_audio(true, true);
            } else {
                self.pending_audio.set(None);
            }
        }
        ok
    }
    pub fn set_subtitle_track(&mut self, id: i32) -> bool {
        unsafe { (self.api.set_subtitle_track)(self.player, id) == 0 }
    }
    pub fn add_subtitle(&mut self, path: &Path) -> Result<(), String> {
        if !self.active_video() {
            return Err("Start or pause a video before adding subtitles.".into());
        }
        let selected = local_file(path)?;
        if !matches!(
            extension(&selected).as_str(),
            "srt"
                | "ass"
                | "ssa"
                | "vtt"
                | "sub"
                | "idx"
                | "smi"
                | "sami"
                | "ttml"
                | "dfxp"
                | "sbv"
                | "scc"
                | "mpl"
                | "txt"
                | "aqt"
                | "jss"
                | "rt"
                | "usf"
        ) {
            return Err("Choose a supported local subtitle file.".into());
        }
        let uri = local_uri(&selected)?;
        if unsafe { (self.api.add_slave)(self.player, 0, uri.as_ptr(), true) } == 0 {
            Ok(())
        } else {
            Err("The playback engine could not attach this subtitle file.".into())
        }
    }
    /// Query only four cached local metadata fields. No preparse or artwork
    /// request is issued. It is normal for tags to arrive after playback starts.
    pub fn metadata(&self) -> Metadata {
        // Keep the descriptor retained for explicit replay after Stop, but
        // never present the stopped/ended/failed file as current metadata.
        if !self.opened || !matches!(unsafe { (self.api.state)(self.player) }, 1 | 2 | 3 | 4) {
            return Metadata::default();
        }
        unsafe {
            let media = (self.api.get_media)(self.player);
            if media.is_null() {
                return Metadata::default();
            }
            // libvlc_meta_t discriminants in the VLC 3 header: Title=0,
            // Artist=1, Genre=2, Album=4. Each non-null metadata string is an
            // allocation owned by VLC's CRT and must be released with libvlc_free.
            let field = |key| {
                let p = (self.api.get_meta)(media, key);
                let value = bounded_native_text(p);
                if !p.is_null() {
                    (self.api.free)(p.cast());
                }
                value
            };
            let result = Metadata {
                title: field(0),
                artist: field(1),
                album: field(4),
                genre: field(2),
            };
            (self.api.media_release)(media);
            result
        }
    }

    /// The installed native engine's available presets, not hardcoded labels.
    /// Off is a separate UI action represented by None in set_equalizer.
    pub fn equalizer_presets(&self) -> Vec<(u32, String)> {
        unsafe {
            (0..(self.api.equalizer_count)().min(128))
                .filter_map(|index| {
                    let name = bounded_native_text((self.api.equalizer_name)(index));
                    if name.is_empty() {
                        None
                    } else {
                        Some((index, name))
                    }
                })
                .collect()
        }
    }

    /// Apply native EQ to the player. LibVLC explicitly copies the settings
    /// (so the short-lived preset handle can be released immediately), applies
    /// them to active audio, and retains them for subsequently played media.
    pub fn set_equalizer(&mut self, preset: Option<u32>) -> Result<(), String> {
        unsafe {
            let handle = match preset {
                None => ptr::null_mut(),
                Some(index) => {
                    if index >= (self.api.equalizer_count)().min(128) {
                        return Err("The selected equalizer preset is not available.".into());
                    }
                    let eq = (self.api.equalizer_new)(index);
                    if eq.is_null() {
                        return Err("Could not create the equalizer preset.".into());
                    }
                    eq
                }
            };
            let result = (self.api.equalizer_set)(self.player, handle);
            if !handle.is_null() {
                (self.api.equalizer_release)(handle);
            }
            if result == 0 {
                Ok(())
            } else {
                Err("The playback engine could not change the equalizer.".into())
            }
        }
    }

    fn active_input(&self) -> bool {
        self.opened && matches!(unsafe { (self.api.state)(self.player) }, 3 | 4)
    }

    /// The native audio sync adjustment for the current input. Positive
    /// advances the *delay* (the audio is presented later); negative is earlier.
    pub fn audio_delay_ms(&self) -> i64 {
        if self.active_input() {
            unsafe { (self.api.audio_delay)(self.player) / 1_000 }
        } else {
            0
        }
    }

    pub fn set_audio_delay_ms(&mut self, ms: i64) -> Result<(), String> {
        let delay = delay_us(ms)?;
        if !self.active_input() {
            return Err("Start or pause playback before changing audio sync.".into());
        }
        let result = unsafe { (self.api.set_audio_delay)(self.player, delay) };
        if result == 0 {
            Ok(())
        } else {
            Err("The playback engine could not change audio sync.".into())
        }
    }

    /// Current native subtitle delay, expressed in Prism's millisecond units.
    /// Positive values display subtitles later, negative earlier.
    pub fn subtitle_delay_ms(&self) -> i64 {
        if self.active_input() {
            unsafe { (self.api.subtitle_delay)(self.player) / 1_000 }
        } else {
            0
        }
    }

    pub fn set_subtitle_delay_ms(&mut self, ms: i64) -> Result<(), String> {
        let delay = delay_us(ms)?;
        if !self.active_input() {
            return Err("Start or pause playback before changing subtitle sync.".into());
        }
        let result = unsafe { (self.api.set_subtitle_delay)(self.player, delay) };
        if result == 0 {
            Ok(())
        } else {
            Err("The playback engine could not change subtitle sync.".into())
        }
    }

    fn active_video(&self) -> bool {
        self.active_input() && self.video_outputs() > 0
    }

    /// Native forward frame-step request. VLC itself handles pausing and
    /// decoding the subsequent frame when the current video's output supports
    /// it. This API has no success/actual-frame timestamp return.
    pub fn next_frame(&mut self) -> Result<(), String> {
        if !self.active_video() {
            return Err("Open and play a video before stepping frames.".into());
        }
        unsafe {
            (self.api.next_frame)(self.player);
        }
        Ok(())
    }

    /// Decoded pixel dimensions, not necessarily the display aspect (sample
    /// aspect ratio and crop may differ). Only queried for an active output.
    pub fn video_size(&self) -> Option<(u32, u32)> {
        if !self.active_video() {
            return None;
        }
        let mut width = 0;
        let mut height = 0;
        if unsafe { (self.api.video_size)(self.player, 0, &mut width, &mut height) } == 0
            && width > 0
            && height > 0
        {
            Some((width, height))
        } else {
            None
        }
    }

    /// Read back a VLC-owned display configuration string after a void setter.
    /// This confirms what the player stored, not the actual output appearance.
    fn stored_ratio(&self, get: unsafe extern "C" fn(Handle) -> *mut c_char) -> Option<String> {
        unsafe {
            let raw = get(self.player);
            if raw.is_null() {
                return None;
            }
            let value = bounded_native_text(raw);
            (self.api.free)(raw.cast());
            if value.is_empty() {
                None
            } else {
                Some(value)
            }
        }
    }

    /// Stored display request, not the measured output geometry.
    pub fn aspect_ratio(&self) -> Option<String> {
        self.stored_ratio(self.api.aspect_ratio)
    }

    /// Stored crop-ratio request, not a measured crop rectangle.
    pub fn crop_ratio(&self) -> Option<String> {
        self.stored_ratio(self.api.crop_geometry)
    }

    /// Stored native pixel scale (0 = automatic fit).
    pub fn zoom(&self) -> f32 {
        unsafe { (self.api.zoom_scale)(self.player) }
    }

    pub fn set_aspect_ratio(&mut self, ratio: Option<&str>) -> Result<(), String> {
        let value = display_ratio(ratio)?;
        if !self.active_video() {
            return Err("Open and play a video before changing its aspect ratio.".into());
        }
        unsafe {
            (self.api.set_aspect_ratio)(
                self.player,
                value.as_ref().map_or(ptr::null(), |v| v.as_ptr()),
            );
        }
        if self.aspect_ratio().as_deref() == ratio {
            Ok(())
        } else {
            Err("The playback engine did not retain the requested aspect ratio.".into())
        }
    }

    pub fn set_crop(&mut self, ratio: Option<&str>) -> Result<(), String> {
        let value = display_ratio(ratio)?;
        if !self.active_video() {
            return Err("Open and play a video before changing its crop.".into());
        }
        unsafe {
            (self.api.set_crop_geometry)(
                self.player,
                value.as_ref().map_or(ptr::null(), |v| v.as_ptr()),
            );
        }
        if self.crop_ratio().as_deref() == ratio {
            Ok(())
        } else {
            Err("The playback engine did not retain the requested crop.".into())
        }
    }

    /// Set native pixel scale (not a multiplier of fitted size). 0 fits the
    /// drawable automatically. Readback confirms the configured value only;
    /// the video output may limit or ignore the actual visual scaling effect.
    pub fn set_zoom(&mut self, scale: f32) -> Result<(), String> {
        let scale = display_scale(scale)?;
        if !self.active_video() {
            return Err("Open and play a video before changing zoom.".into());
        }
        unsafe {
            (self.api.set_zoom_scale)(self.player, scale);
        }
        let value = self.zoom();
        if (value - scale).abs() <= 0.001 {
            Ok(())
        } else {
            Err("The playback engine did not retain the requested zoom.".into())
        }
    }

    pub fn video_outputs(&self) -> u32 {
        unsafe { (self.api.has_vout)(self.player) }
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        unsafe {
            (self.api.stop)(self.player);
            (self.api.player_release)(self.player);
            (self.api.release)(self.instance);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Write,
        thread,
        time::{Duration, Instant},
    };
    #[test]
    fn uri_percent_encodes_local_unicode_and_reserved_chars() {
        let uri = local_uri(Path::new(r"C:\Music Folder\ファイル #1%.srt")).unwrap();
        assert_eq!(
            uri.to_str().unwrap(),
            "file:///C:/Music%20Folder/%E3%83%95%E3%82%A1%E3%82%A4%E3%83%AB%20%231%25.srt"
        );
    }
    #[test]
    fn native_labels_are_bounded_and_sanitized() {
        let raw = CString::new(" \tA\u{202e}rtist\u{001b}\n  Album\u{2069} ").unwrap();
        assert_eq!(unsafe { bounded_native_text(raw.as_ptr()) }, "Artist Album");
        assert_eq!(unsafe { bounded_native_text(ptr::null()) }, "");
        let huge = CString::new("x".repeat(8192)).unwrap();
        assert_eq!(
            unsafe { bounded_native_text(huge.as_ptr()) }
                .chars()
                .count(),
            256
        );
        let invalid = CString::new(vec![b'a', 0xff, b'b']).unwrap();
        assert_eq!(
            unsafe { bounded_native_text(invalid.as_ptr()) },
            "a\u{fffd}b"
        );
    }
    #[test]
    fn track_names_use_bounded_clean_text_and_fallback() {
        let dirty = CString::new(" Track\n \u{202e}Name\u{001b} ").unwrap();
        assert_eq!(unsafe { track_label(7, dirty.as_ptr()) }, "Track Name");
        let blank = CString::new("\t\u{2069}").unwrap();
        assert_eq!(unsafe { track_label(7, blank.as_ptr()) }, "Track 7");
        assert_eq!(unsafe { track_label(4, ptr::null()) }, "Track 4");
        let huge = CString::new("z".repeat(8192)).unwrap();
        assert_eq!(
            unsafe { track_label(3, huge.as_ptr()) }.chars().count(),
            256
        );
    }
    #[test]
    fn pending_audio_deadline_covers_startup_and_active_output() {
        let now = Instant::now();
        let mut p = PendingAudio {
            volume: true,
            mute: true,
            wait_until: now + Duration::from_secs(15),
            active_until: None,
            next_poll: now,
            matched: false,
        };
        assert!(!p.expired(now + Duration::from_secs(14)));
        assert!(p.expired(now + Duration::from_secs(15)));
        p.active_until = Some(now + Duration::from_secs(3));
        assert!(!p.expired(now + Duration::from_secs(2)));
        assert!(p.expired(now + Duration::from_secs(3)));
    }
    #[test]
    fn playback_adjustment_values_are_bounded_and_canonical() {
        assert_eq!(delay_us(-250).unwrap(), -250_000);
        assert_eq!(delay_us(60_000).unwrap(), 60_000_000);
        assert!(delay_us(i64::MAX).is_err());
        assert!(delay_us(i64::MIN).is_err());
        for r in [
            "1:1", "4:3", "5:4", "16:9", "16:10", "21:9", "221:100", "235:100", "239:100",
        ] {
            assert_eq!(
                display_ratio(Some(r)).unwrap().unwrap().to_str().unwrap(),
                r
            );
        }
        assert!(display_ratio(None).unwrap().is_none());
        for r in [
            "",
            "1:0",
            "0:1",
            "16:9\0",
            "4:3:2",
            "--video-filter",
            "5000x5000+0+0",
            "2.35:1",
            " 4:3",
        ] {
            assert!(display_ratio(Some(r)).is_err());
        }
        for f in [0.0, 1.0, 1.25, 1.5, 2.0] {
            assert_eq!(display_scale(f).unwrap(), f);
        }
        for f in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            -1.0,
            0.5,
            8.0,
            1.1,
        ] {
            assert!(display_scale(f).is_err());
        }
    }
    #[test]
    fn rejects_remote_and_device_names() {
        for p in [
            r"\\example.invalid\share\file.mp4",
            r"\\?\UNC\example.invalid\share\file.mp4",
            r"\\.\PhysicalDrive0",
        ] {
            assert!(!local_disk(Path::new(p)));
        }
    }
    #[test]
    #[ignore = "exercises installed LibVLC with a temporary synthetic zero-PCM WAV"]
    fn installed_engine_silent_wav() {
        let path = std::env::temp_dir().join(format!(
            "prism-engine-test-{}-silent.wav",
            std::process::id()
        ));
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_file(&self.0);
            }
        }
        let _cleanup = Cleanup(path.clone());
        let subtitle = std::env::temp_dir().join(format!(
            "prism-engine-test-{}-synthetic.srt",
            std::process::id()
        ));
        let mut sub = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&subtitle)
            .unwrap();
        let _cleanup_sub = Cleanup(subtitle.clone());
        sub.write_all(b"1\n00:00:01,000 --> 00:00:02,000\nSynthetic fixture only.\n")
            .unwrap();
        drop(sub);
        let n = 8 * 8_000 * 2u32;
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(36 + n).to_le_bytes()).unwrap();
        f.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0").unwrap();
        f.write_all(&8_000u32.to_le_bytes()).unwrap();
        f.write_all(&16_000u32.to_le_bytes()).unwrap();
        f.write_all(&2u16.to_le_bytes()).unwrap();
        f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&n.to_le_bytes()).unwrap();
        f.write_all(&vec![0u8; n as usize]).unwrap();
        drop(f);
        let mut e = Engine::new(0).expect("installed VLC engine");
        assert_eq!(e.metadata(), Metadata::default());
        assert!(e.set_audio_delay_ms(250).is_err());
        assert!(e.set_subtitle_delay_ms(-300).is_err());
        assert!(e.next_frame().is_err());
        assert!(e.video_size().is_none());
        assert!(e.set_aspect_ratio(Some("4:3")).is_err());
        assert!(e.set_crop(Some("16:9")).is_err());
        assert!(e.set_zoom(1.25).is_err());
        let presets = e.equalizer_presets();
        assert!(!presets.is_empty());
        assert!(presets.iter().all(|(_, name)| !name.is_empty()));
        assert!(e.set_equalizer(Some(u32::MAX)).is_err());
        e.set_equalizer(Some(presets[0].0))
            .expect("native EQ before playback");
        e.set_volume(67);
        e.set_mute(false);
        e.open(&path).expect("silent WAV");
        let wait = |e: &Engine, predicate: fn(Status) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(8);
            while Instant::now() < deadline {
                let s = e.status();
                if predicate(s) {
                    return s;
                }
                assert_ne!(s.state, 7, "VLC error state");
                thread::sleep(Duration::from_millis(40));
            }
            panic!("status did not converge: {:?}", e.status());
        };
        assert!(
            (wait(&e, |s| s.state == 3
                && s.duration > 0
                && s.volume == 67
                && !s.muted)
            .duration
                - 8000)
                .abs()
                < 100
        );
        assert!(e.video_outputs() == 0);
        assert!(
            e.add_subtitle(&subtitle).is_err(),
            "audio-only must not attach subtitles"
        );
        e.set_audio_delay_ms(250).expect("native audio delay");
        assert_eq!(e.audio_delay_ms(), 250);
        e.set_audio_delay_ms(-400)
            .expect("native negative audio delay");
        assert_eq!(e.audio_delay_ms(), -400);
        assert!(e.set_audio_delay_ms(60_001).is_err());
        assert_eq!(e.audio_delay_ms(), -400);
        e.set_audio_delay_ms(0).expect("native audio delay reset");
        assert_eq!(e.audio_delay_ms(), 0);
        assert!(e.next_frame().is_err());
        assert!(e.video_size().is_none());
        // VLC provides the local filename fallback; no remote parse needed.
        assert!(!e.metadata().title.is_empty());
        for _ in 0..32 {
            assert!(e.metadata().artist.is_empty());
        }
        e.set_equalizer(Some(presets.last().unwrap().0))
            .expect("native live EQ");
        e.set_equalizer(None).expect("disable native live EQ");
        e.toggle_pause();
        wait(&e, |s| s.state == 4);
        e.seek(3000);
        wait(&e, |s| s.time >= 2500);
        e.set_volume(35);
        e.set_mute(true);
        e.set_rate(1.25);
        assert!(e.status().seekable);
        wait(&e, |s| {
            s.volume == 35 && s.muted && (s.rate - 1.25).abs() < 0.01
        });
        e.toggle_pause();
        wait(&e, |s| s.state == 3);
        e.stop();
        assert_eq!(e.status().state, 5);
        assert_eq!(e.metadata(), Metadata::default());
        assert!(
            e.add_subtitle(&subtitle).is_err(),
            "stopped must not attach subtitles"
        );
        // Preserve the deliberately retained descriptor for an explicit replay.
        e.toggle_pause();
        wait(&e, |s| s.state == 3 && s.duration > 0);
        assert!(!e.metadata().title.is_empty());
        e.stop();

        // Actual native 3.x output retains the previous volume/mute over a
        // new input despite early setters. Poll status exactly as the app
        // does, without a second manual setter. Verify raw VLC getters (not
        // the Status unavailable-output fallback) and pending completion.
        for (volume, muted) in [
            (11, true),
            (32, false),
            (7, true),
            (19, false),
            (0, true),
            (53, false),
        ] {
            e.set_mute(!muted); // conflicting older request
            e.set_volume(volume);
            e.set_mute(muted); // most recent explicit mute intent
            e.open(&path).unwrap();
            let end = Instant::now() + Duration::from_secs(8);
            loop {
                let s = e.status();
                let actual = unsafe { ((e.api.volume)(e.player), (e.api.muted)(e.player)) };
                if s.state == 3
                    && actual == (volume, i32::from(muted))
                    && e.pending_audio.get().is_none()
                {
                    println!("native transition volume={volume} muted={muted}: {actual:?}");
                    break;
                }
                assert!(Instant::now() < end, "audio controls not acknowledged: requested {volume}/{muted}, raw {actual:?}, {s:?}");
                assert_ne!(s.state, 7);
                thread::sleep(Duration::from_millis(40));
            }
            e.stop();
        }

        // After acknowledgement, an independent native setter on this test
        // player's own audio output must not be overwritten by status polls.
        e.open(&path).unwrap();
        let end = Instant::now() + Duration::from_secs(8);
        while e.pending_audio.get().is_some() && Instant::now() < end {
            let _ = e.status();
            thread::sleep(Duration::from_millis(40));
        }
        assert!(e.pending_audio.get().is_none());
        assert_eq!(unsafe { (e.api.set_volume)(e.player, 18) }, 0);
        unsafe {
            (e.api.set_mute)(e.player, 1);
        }
        wait(&e, |s| s.state == 3 && s.volume == 18 && s.muted);
        for _ in 0..8 {
            thread::sleep(Duration::from_millis(100));
            assert_eq!(
                unsafe { ((e.api.volume)(e.player), (e.api.muted)(e.player)) },
                (18, 1)
            );
            let _ = e.status();
            assert!(e.pending_audio.get().is_none());
        }
        e.stop();
    }
}

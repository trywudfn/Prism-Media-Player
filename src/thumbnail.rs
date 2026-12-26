//! Optional local video timeline previews. The primary media player is never
//! sought, paused, or retargeted by this module. One lazy independent decoder produces
//! at most one bounded in-memory frame per stable hover request.
use std::{
    cell::UnsafeCell,
    ffi::{c_char, c_void, CStr, CString},
    fs::{self, File},
    io::Read,
    marker::PhantomData,
    os::windows::ffi::OsStrExt,
    path::{Component, Path, PathBuf, Prefix},
    ptr::{null, null_mut},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering},
        mpsc::{self, Receiver},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    Storage::FileSystem::GetDriveTypeW,
    System::LibraryLoader::{
        GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        LOAD_LIBRARY_SEARCH_SYSTEM32,
    },
    UI::WindowsAndMessaging::*,
};
const VLC_DLL: &str = r"C:\Program Files\VideoLAN\VLC\libvlc.dll";
const MAX_W: u32 = 160;
const MAX_H: u32 = 90;
const ALIGN: usize = 32;
const MAX_PLANE: usize = 640 * 96; // 32-byte aligned pitch/lines including padding
const STABLE: Duration = Duration::from_millis(450);
const DECODE_LIMIT: Duration = Duration::from_millis(3200);
const BUCKET_MS: i64 = 1000;
const POPUP_CLASS: &str = "PrismTimelinePreview";
type Handle = *mut c_void;
type VideoLock = unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> *mut c_void;
type VideoUnlock = unsafe extern "C" fn(*mut c_void, *mut c_void, *const *mut c_void);
type VideoDisplay = unsafe extern "C" fn(*mut c_void, *mut c_void);
type VideoSetup = unsafe extern "C" fn(
    *mut *mut c_void,
    *mut c_char,
    *mut u32,
    *mut u32,
    *mut u32,
    *mut u32,
) -> u32;
type VideoCleanup = unsafe extern "C" fn(*mut c_void);
struct Library(HMODULE);
impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0);
        }
    }
}
macro_rules! api{
    ($($field:ident:$ty:ty=>$symbol:literal),+ $(,)?)=>{
        struct Api{$($field:$ty),+}
        impl Api{fn load(lib:&Library)->Option<Self>{unsafe{Some(Self{
            $($field:{
                let raw=GetProcAddress(lib.0,concat!($symbol,"\0").as_ptr())?;
                std::mem::transmute::<unsafe extern "system" fn()->isize,$ty>(raw)
            }),+
        })}}}
    }
}
api! {
    new:unsafe extern "C" fn(i32,*const *const c_char)->Handle=>"libvlc_new",
    release:unsafe extern "C" fn(Handle) -> () =>"libvlc_release",
    version:unsafe extern "C" fn()->*const c_char=>"libvlc_get_version",
    player_new:unsafe extern "C" fn(Handle)->Handle=>"libvlc_media_player_new",
    player_release:unsafe extern "C" fn(Handle) -> () =>"libvlc_media_player_release",
    media_new:unsafe extern "C" fn(Handle,*const c_char)->Handle=>"libvlc_media_new_path",
    media_release:unsafe extern "C" fn(Handle) -> () =>"libvlc_media_release",
    set_media:unsafe extern "C" fn(Handle,Handle) -> () =>"libvlc_media_player_set_media",
    play:unsafe extern "C" fn(Handle)->i32=>"libvlc_media_player_play",
    stop:unsafe extern "C" fn(Handle) -> () =>"libvlc_media_player_stop",
    mute:unsafe extern "C" fn(Handle,i32) -> () =>"libvlc_audio_set_mute",
    state:unsafe extern "C" fn(Handle)->i32=>"libvlc_media_player_get_state",
    get_time:unsafe extern "C" fn(Handle)->i64=>"libvlc_media_player_get_time",
    set_time:unsafe extern "C" fn(Handle,i64) -> () =>"libvlc_media_player_set_time",
    length:unsafe extern "C" fn(Handle)->i64=>"libvlc_media_player_get_length",
    seekable:unsafe extern "C" fn(Handle)->i32=>"libvlc_media_player_is_seekable",
    callbacks:unsafe extern "C" fn(Handle,Option<VideoLock>,Option<VideoUnlock>,Option<VideoDisplay>,*mut c_void) -> () =>"libvlc_video_set_callbacks",
    format:unsafe extern "C" fn(Handle,Option<VideoSetup>,Option<VideoCleanup>) -> () =>"libvlc_video_set_format_callbacks",
}
struct Decoder {
    api: Api,
    instance: Handle,
    player: Handle,
    sink: Box<Sink>,
    _lib: Library,
}
impl Decoder {
    fn new(aspect: Option<(u32, u32)>) -> Option<Self> {
        let wide: Vec<_> = Path::new(VLC_DLL)
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect();
        unsafe {
            let dll = LoadLibraryExW(
                wide.as_ptr(),
                0,
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if dll == 0 {
                return None;
            }
            let library = Library(dll);
            let api = Api::load(&library)?;
            let version = (api.version)();
            if version.is_null() || !CStr::from_ptr(version).to_bytes().starts_with(b"3.") {
                return None;
            }
            // No audio, no external artwork/metadata, no auto subtitles or
            // normal VLC configuration. Memory output only; no snapshot files.
            let args = [
                b"--ignore-config\0".as_ptr().cast::<c_char>(),
                b"--no-metadata-network-access\0".as_ptr().cast::<c_char>(),
                b"--no-audio\0".as_ptr().cast::<c_char>(),
                b"--no-spu\0".as_ptr().cast::<c_char>(),
                b"--no-video-title-show\0".as_ptr().cast::<c_char>(),
                b"--no-osd\0".as_ptr().cast::<c_char>(),
                b"--no-sub-autodetect-file\0".as_ptr().cast::<c_char>(),
                b"--file-caching=100\0".as_ptr().cast::<c_char>(),
                b"--avcodec-hw=none\0".as_ptr().cast::<c_char>(),
            ];
            let instance = (api.new)(args.len() as i32, args.as_ptr());
            if instance.is_null() {
                return None;
            }
            let player = (api.player_new)(instance);
            if player.is_null() {
                (api.release)(instance);
                return None;
            }
            let d = Self {
                api,
                instance,
                player,
                sink: Box::new(Sink::new(aspect)),
                _lib: library,
            };
            (d.api.callbacks)(
                player,
                Some(lock_frame),
                Some(unlock_frame),
                Some(display_frame),
                (&*d.sink as *const Sink).cast_mut().cast(),
            );
            (d.api.format)(player, Some(setup_format), Some(cleanup_format));
            Some(d)
        }
    }
    unsafe fn open(&self, path: &CStr) -> bool {
        let media = (self.api.media_new)(self.instance, path.as_ptr());
        if media.is_null() {
            return false;
        }
        (self.api.set_media)(self.player, media);
        (self.api.media_release)(media);
        (self.api.mute)(self.player, 1);
        (self.api.play)(self.player) == 0
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe {
            (self.api.stop)(self.player); // callbacks quiesce before destroying sink
            (self.api.player_release)(self.player);
            (self.api.release)(self.instance);
        }
    }
}
#[derive(Debug)]
struct Frame {
    w: u32,
    h: u32,
    pixels: Vec<u8>,
    time_ms: i64,
}
struct Sink {
    aspect: Option<(u32, u32)>,
    // At most one format buffer/output. A format change that overlaps cleanup
    // fails instead of allocating more memory. No UI thread touches this sink.
    active_formats: AtomicUsize,
    format_ptr: AtomicPtr<Format>,
    arm: AtomicBool,
    latest: Mutex<Option<Frame>>,
}
impl Sink {
    fn new(aspect: Option<(u32, u32)>) -> Self {
        Self {
            aspect,
            active_formats: AtomicUsize::new(0),
            format_ptr: AtomicPtr::new(null_mut()),
            arm: AtomicBool::new(false),
            latest: Mutex::new(None),
        }
    }
}
impl Drop for Sink {
    fn drop(&mut self) {
        // Decoder Drop has synchronously stopped/released the player and
        // instance before this boxed sink is released. If a failed output
        // setup omitted its normal cleanup callback, reclaim its sole buffer.
        let ptr = self.format_ptr.swap(null_mut(), Ordering::AcqRel);
        if !ptr.is_null() {
            unsafe {
                drop(Box::from_raw(ptr));
            }
        }
    }
}
#[repr(align(32))]
struct Plane([u8; MAX_PLANE]);
struct Format {
    sink: *const Sink,
    w: u32,
    h: u32,
    pitch: usize,
    // VLC 3 vmem calls lock -> copies pixels -> unlock -> display in its own
    // output thread. Only that context touches this aligned plane. The worker
    // sees a separate owned copy through the sink's mutex.
    plane: UnsafeCell<Plane>,
}
fn fit_dims(w: u32, h: u32, aspect: Option<(u32, u32)>) -> Option<(u32, u32)> {
    let (a, b) = aspect
        .filter(|(a, b)| *a > 0 && *b > 0 && *a <= 32768 && *b <= 32768)
        .unwrap_or((w, h));
    if a == 0 || b == 0 || w == 0 || h == 0 {
        return None;
    }
    let (a, b) = (a as u64, b as u64);
    if a * MAX_H as u64 >= b * MAX_W as u64 {
        Some((
            MAX_W,
            ((b * MAX_W as u64 + a / 2) / a).clamp(1, MAX_H as u64) as u32,
        ))
    } else {
        Some((
            ((a * MAX_H as u64 + b / 2) / b).clamp(1, MAX_W as u64) as u32,
            MAX_H,
        ))
    }
}
fn aligned(n: usize) -> usize {
    (n + ALIGN - 1) & !(ALIGN - 1)
}
unsafe extern "C" fn setup_format(
    opaque: *mut *mut c_void,
    chroma: *mut c_char,
    width: *mut u32,
    height: *mut u32,
    pitches: *mut u32,
    lines: *mut u32,
) -> u32 {
    if opaque.is_null()
        || (*opaque).is_null()
        || chroma.is_null()
        || width.is_null()
        || height.is_null()
        || pitches.is_null()
        || lines.is_null()
    {
        return 0;
    }
    let sink = &*((*opaque).cast::<Sink>());
    let Some((w, h)) = fit_dims(*width, *height, sink.aspect) else {
        return 0;
    };
    let pitch = aligned(w as usize * 4);
    let rows = aligned(h as usize);
    if pitch * rows > MAX_PLANE
        || sink
            .active_formats
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
    {
        return 0;
    }
    let ctx = Box::new(Format {
        sink: sink as *const Sink,
        w,
        h,
        pitch,
        plane: UnsafeCell::new(Plane([0; MAX_PLANE])),
    });
    std::ptr::copy_nonoverlapping(b"RV32".as_ptr(), chroma.cast::<u8>(), 4);
    *width = w;
    *height = h;
    *pitches = pitch as u32;
    *lines = rows as u32;
    let ptr = Box::into_raw(ctx);
    sink.format_ptr.store(ptr, Ordering::Release);
    *opaque = ptr.cast();
    1
}
unsafe extern "C" fn cleanup_format(opaque: *mut c_void) {
    if opaque.is_null() {
        return;
    }
    let ptr = opaque.cast::<Format>();
    let sink = &*(*ptr).sink;
    if sink
        .format_ptr
        .compare_exchange(ptr, null_mut(), Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        drop(Box::from_raw(ptr));
        sink.active_formats.store(0, Ordering::Release);
    }
}
unsafe extern "C" fn lock_frame(opaque: *mut c_void, planes: *mut *mut c_void) -> *mut c_void {
    // VLC's callback contract supplies a live initialized per-format opaque
    // context with exactly one RV32 plane. Keep this plane valid through display.
    if planes.is_null() {
        return null_mut();
    }
    if opaque.is_null() {
        *planes = null_mut();
        return null_mut();
    }
    let f = &*opaque.cast::<Format>();
    *planes = (*f.plane.get()).0.as_mut_ptr().cast();
    opaque
}
unsafe extern "C" fn unlock_frame(
    _opaque: *mut c_void,
    _picture: *mut c_void,
    _planes: *const *mut c_void,
) {
}
unsafe extern "C" fn display_frame(opaque: *mut c_void, picture: *mut c_void) {
    if opaque.is_null() || picture != opaque {
        return;
    }
    let f = &*opaque.cast::<Format>();
    let sink = &*f.sink;
    // At most one actual frame requested, copied only on timed display.
    if sink.format_ptr.load(Ordering::Acquire) != opaque.cast::<Format>()
        || !sink.arm.swap(false, Ordering::AcqRel)
    {
        return;
    }
    let mut pixels = vec![0u8; f.w as usize * f.h as usize * 4];
    let row = f.w as usize * 4;
    let base = (*f.plane.get()).0.as_ptr();
    for y in 0..f.h as usize {
        std::ptr::copy_nonoverlapping(base.add(y * f.pitch), pixels.as_mut_ptr().add(y * row), row);
    }
    for p in pixels.chunks_exact_mut(4) {
        p[3] = 255
    }
    if let Ok(mut latest) = sink.latest.lock() {
        *latest = Some(Frame {
            w: f.w,
            h: f.h,
            pixels,
            time_ms: 0,
        });
    }
}
fn video_ext(path: &Path) -> Option<String> {
    let s = path.extension()?.to_str()?.to_ascii_lowercase();
    matches!(
        s.as_str(),
        "avi"
            | "mp4"
            | "m4v"
            | "mov"
            | "qt"
            | "mkv"
            | "webm"
            | "mpg"
            | "mpeg"
            | "vob"
            | "ts"
            | "mts"
            | "m2ts"
            | "ogv"
            | "ogg"
            | "wmv"
            | "asf"
            | "flv"
            | "f4v"
            | "3gp"
            | "3g2"
    )
    .then_some(s)
}
fn local_disk(p: &Path) -> bool {
    let drive = match p.components().next() {
        Some(Component::Prefix(pr)) => match pr.kind() {
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => d,
            _ => return false,
        },
        _ => return false,
    };
    if !p.is_absolute() {
        return false;
    }
    let root = [drive as u16, b':' as u16, b'\\' as u16, 0];
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6)
}
fn recognized_container(ext: &str, b: &[u8]) -> bool {
    // Conservatively require a recognizable local media container signature.
    // Unknown formats remain playable in the main player, just without preview.
    match ext {
        "avi" => b.starts_with(b"RIFF") && b.get(8..12) == Some(b"AVI "),
        "mp4" | "m4v" | "mov" | "qt" | "f4v" | "3gp" | "3g2" => matches!(
            b.get(4..8),
            Some(b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip")
        ),
        "mkv" | "webm" => b.starts_with(b"\x1a\x45\xdf\xa3"),
        "mpg" | "mpeg" | "vob" => b.starts_with(b"\0\0\x01\xba") || b.starts_with(b"\0\0\x01\xb3"),
        "ts" | "mts" | "m2ts" => {
            (b.get(0) == Some(&0x47) && b.get(188) == Some(&0x47) && b.get(376) == Some(&0x47))
                || (b.get(4) == Some(&0x47)
                    && b.get(196) == Some(&0x47)
                    && b.get(388) == Some(&0x47))
        }
        "ogv" | "ogg" => b.starts_with(b"OggS"),
        "wmv" | "asf" => {
            b.starts_with(b"\x30\x26\xb2\x75\x8e\x66\xcf\x11\xa6\xd9\0\xaa\0\x62\xce\x6c")
        }
        "flv" => b.starts_with(b"FLV\x01"),
        _ => false,
    }
}
fn selected_path(path: &Path) -> Option<CString> {
    // Match the main engine's local disk/ordinary path checks. No UNC, URL,
    // alternate stream, nested item, or automatic directory scan.
    if !local_disk(path) || video_ext(path).is_none() {
        return None;
    }
    let canonical = fs::canonicalize(path).ok()?;
    if !local_disk(&canonical) || !canonical.is_file() {
        return None;
    }
    let ext = video_ext(&canonical)?;
    let normal = canonical
        .to_str()?
        .strip_prefix(r"\\?\")
        .unwrap_or(canonical.to_str()?);
    if normal.encode_utf16().count() >= 260
        || normal.split(['\\', '/']).any(|s| s.ends_with(['.', ' ']))
        || normal.as_bytes().iter().skip(2).any(|&b| b == b':')
    {
        return None;
    }
    let mut file = File::open(&canonical).ok()?;
    let mut bytes = [0u8; 4096];
    let len = file.read(&mut bytes).ok()?;
    if !recognized_container(&ext, &bytes[..len]) {
        return None;
    }
    CString::new(normal).ok()
}
#[derive(Clone, PartialEq, Eq, Debug)]
struct Key {
    path: PathBuf,
    target: i64,
    duration: i64,
    aspect: Option<(u32, u32)>,
}
struct Request {
    generation: u64,
    key: Key,
}
fn decode(key: &Key, cancel: &AtomicBool) -> Option<Frame> {
    let deadline = Instant::now() + DECODE_LIMIT;
    if cancel.load(Ordering::Acquire) {
        return None;
    }
    let path = selected_path(&key.path)?;
    if cancel.load(Ordering::Acquire) || Instant::now() >= deadline {
        return None;
    }
    let decoder = Decoder::new(key.aspect)?;
    if cancel.load(Ordering::Acquire) || Instant::now() >= deadline {
        return None;
    }
    let sink = &*decoder.sink;
    let api = &decoder.api;
    let player = decoder.player;
    unsafe {
        if cancel.load(Ordering::Acquire) || !decoder.open(&path) {
            return None;
        }
        let mut observed_len = 0;
        while Instant::now() < deadline && !cancel.load(Ordering::Acquire) {
            let state = (api.state)(player);
            if state == 7 || state == 6 {
                return None;
            }
            let len = (api.length)(player);
            if state == 3 && len > 0 && (api.seekable)(player) != 0 {
                observed_len = len;
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        if observed_len <= 0 || cancel.load(Ordering::Acquire) {
            return None;
        }
        // A replaced/truncated file or substantially different timeline must
        // not show unrelated content at a misleading hover timestamp.
        let tolerance = (key.duration / 100).clamp(1000, 5000) as u64;
        if key.duration <= 0 || observed_len.abs_diff(key.duration) > tolerance {
            return None;
        }
        let target = key.target.clamp(0, observed_len.saturating_sub(600).max(0));
        (api.set_time)(player, target);
        // Wait for decoder clock to acknowledge the seek before requesting a
        // new timed display frame. Approximate timestamp, not frame-exact.
        let settled_at = Instant::now() + Duration::from_millis(80);
        let mut armed = false;
        while Instant::now() < deadline && !cancel.load(Ordering::Acquire) {
            let now = (api.get_time)(player);
            let state = (api.state)(player);
            if state == 7 || state == 6 {
                return None;
            }
            if !armed
                && Instant::now() >= settled_at
                && now >= target.saturating_sub(300)
                && now <= target.saturating_add(850)
            {
                sink.arm.store(true, Ordering::Release);
                armed = true;
            }
            if armed {
                if let Ok(mut latest) = sink.latest.lock() {
                    if let Some(mut f) = latest.take() {
                        if now >= 0
                            && now >= target.saturating_sub(400)
                            && now <= target.saturating_add(1200)
                        {
                            f.time_ms = now;
                            return Some(f);
                        } else {
                            return None;
                        }
                    }
                }
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
    None
    // Decoder owns its boxed sink and tears down VLC before releasing it.
}
struct Worker {
    request: Request,
    cancel: Arc<AtomicBool>,
    join: JoinHandle<()>,
    rx: Receiver<Option<Frame>>,
}
struct Intent {
    key: Key,
    point: POINT,
    since: Instant,
    issued: bool,
}
#[derive(Default)]
struct PopupState {
    frame: Option<Frame>,
}
pub struct Preview {
    owner: HWND,
    generation: u64,
    intent: Option<Intent>,
    pending: Option<Request>,
    worker: Option<Worker>,
    popup: HWND,
    state: Option<Box<PopupState>>,
    closed: bool,
    // The popup and its raw state pointer belong only to the creating UI thread.
    _ui_thread: PhantomData<Rc<()>>,
}
impl Preview {
    pub fn new(owner: HWND) -> Self {
        Self {
            owner,
            generation: 0,
            intent: None,
            pending: None,
            worker: None,
            popup: 0,
            state: None,
            closed: false,
            _ui_thread: PhantomData,
        }
    }
    pub fn hover(
        &mut self,
        path: &Path,
        time_ms: i64,
        duration: i64,
        point: POINT,
        aspect: Option<(u32, u32)>,
    ) {
        if self.closed {
            return;
        }
        if self.popup != 0 && !self.popup_valid() {
            self.release_popup();
            self.intent = None;
            self.pending = None;
            self.cancel_worker();
        }
        if duration <= 0 || !path.is_absolute() || video_ext(path).is_none() {
            self.hide();
            return;
        }
        let target = (time_ms.clamp(0, duration) / BUCKET_MS * BUCKET_MS)
            .min(duration.saturating_sub(600).max(0));
        let key = Key {
            path: path.to_owned(),
            target,
            duration,
            aspect,
        };
        let same = self.intent.as_ref().is_some_and(|i| i.key == key);
        if !same {
            self.generation = self.generation.wrapping_add(1);
            self.cancel_worker();
            self.pending = None;
            self.hide_popup();
            self.intent = Some(Intent {
                key,
                point,
                since: Instant::now(),
                issued: false,
            });
        } else if let Some(i) = self.intent.as_mut() {
            i.point = point;
        }
        if let Some(i) = self.intent.as_mut() {
            if !i.issued && i.since.elapsed() >= STABLE {
                i.issued = true;
                self.pending = Some(Request {
                    generation: self.generation,
                    key: i.key.clone(),
                });
            }
        }
        self.poll();
        if self.is_shown() && !self.position_popup(point) {
            self.hide_popup();
        }
    }
    pub fn poll(&mut self) {
        if self.closed {
            return;
        }
        if self.worker.as_ref().is_some_and(|w| w.join.is_finished()) {
            let w = self.worker.take().unwrap();
            let _ = w.join.join();
            if let Ok(Some(frame)) = w.rx.try_recv() {
                if !w.cancel.load(Ordering::Acquire)
                    && w.request.generation == self.generation
                    && self.intent.as_ref().is_some_and(|i| i.key == w.request.key)
                {
                    self.show_frame(frame);
                }
            }
        }
        if self.worker.is_none() {
            if let Some(request) = self.pending.take() {
                if request.generation == self.generation
                    && self.intent.as_ref().is_some_and(|i| i.key == request.key)
                {
                    let key = request.key.clone();
                    let cancel = Arc::new(AtomicBool::new(false));
                    let thread_cancel = cancel.clone();
                    let (tx, rx) = mpsc::channel();
                    // A worker owns the entire decoder lifetime; no persistent
                    // second LibVLC process/engine while the user is not previewing.
                    if let Ok(join) = thread::Builder::new()
                        .name("prism-timeline-preview".into())
                        .spawn(move || {
                            let frame = decode(&key, &thread_cancel);
                            if !thread_cancel.load(Ordering::Acquire) {
                                let _ = tx.send(frame);
                            }
                        })
                    {
                        self.worker = Some(Worker {
                            request,
                            cancel,
                            join,
                            rx,
                        });
                    }
                }
            }
        }
    }
    fn cancel_worker(&self) {
        if let Some(w) = &self.worker {
            w.cancel.store(true, Ordering::Release);
        }
    }
    pub fn hide(&mut self) {
        if self.intent.is_some() || self.pending.is_some() || self.is_shown() {
            self.generation = self.generation.wrapping_add(1);
        }
        self.intent = None;
        self.pending = None;
        self.cancel_worker();
        self.hide_popup();
        self.poll();
    }
    fn popup_bound(&self) -> bool {
        let Some(state) = self.state.as_ref() else {
            return false;
        };
        if self.popup == 0 {
            return false;
        }
        unsafe {
            if IsWindow(self.popup) == 0
                || GetWindowLongPtrW(self.popup, GWLP_USERDATA)
                    != (&**state as *const PopupState) as isize
            {
                return false;
            }
            let mut class = [0u16; 64];
            let n = GetClassNameW(self.popup, class.as_mut_ptr(), class.len() as i32);
            n > 0
                && class[..n as usize]
                    .iter()
                    .copied()
                    .eq(POPUP_CLASS.encode_utf16())
        }
    }
    fn popup_valid(&self) -> bool {
        self.popup_bound() && unsafe { GetWindow(self.popup, GW_OWNER) == self.owner }
    }
    fn release_popup(&mut self) {
        // A destroyed HWND can be reused. Only act on the exact owned/native
        // class and state identity, and detach the pointer before destroying.
        if self.popup_bound() {
            unsafe {
                ShowWindow(self.popup, SW_HIDE);
                SetWindowLongPtrW(self.popup, GWLP_USERDATA, 0);
                DestroyWindow(self.popup);
            }
        }
        self.popup = 0;
        self.state = None;
    }
    pub fn is_shown(&self) -> bool {
        self.state.as_ref().is_some_and(|s| s.frame.is_some())
            && self.popup_valid()
            && unsafe { IsWindowVisible(self.popup) != 0 }
    }
    /// Internal synthetic self-test observation (RGB center, dimensions, clock).
    /// Returns only the actual currently shown frame, without opening new files.
    pub fn qa_frame_sample(&self) -> Option<(u32, u32, [u8; 3], i64)> {
        if !self.is_shown() {
            return None;
        }
        let f = self.state.as_ref()?.frame.as_ref()?;
        let i = ((f.h / 2 * f.w + f.w / 2) * 4) as usize;
        let p = f.pixels.get(i..i + 3)?;
        Some((f.w, f.h, [p[2], p[1], p[0]], f.time_ms))
    }
    pub fn shutdown(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.hide();
        self.release_popup();
        // Best-effort bounded join: cancellation is checked by decoder worker
        // every 20ms, but a third-party plugin may block inside synchronous
        // stop/release. Never freeze the UI indefinitely; its thread still
        // owns all callback buffers until libvlc actually returns.
        if let Some(w) = self.worker.take() {
            w.cancel.store(true, Ordering::Release);
            let until = Instant::now() + Duration::from_millis(200);
            while !w.join.is_finished() && Instant::now() < until {
                thread::sleep(Duration::from_millis(10));
            }
            if w.join.is_finished() {
                let _ = w.join.join();
            }
        }
    }
    fn hide_popup(&mut self) {
        if let Some(s) = self.state.as_mut() {
            s.frame = None;
        }
        if self.popup_valid() {
            unsafe {
                ShowWindow(self.popup, SW_HIDE);
            }
        } else if self.popup != 0 {
            self.release_popup();
        }
    }
    fn show_frame(&mut self, frame: Frame) {
        if frame.w == 0
            || frame.h == 0
            || frame.w > MAX_W
            || frame.h > MAX_H
            || frame.pixels.len() != frame.w as usize * frame.h as usize * 4
        {
            return;
        }
        if self.closed || unsafe { IsWindow(self.owner) == 0 || IsIconic(self.owner) != 0 } {
            return;
        }
        if self.popup != 0 && !self.popup_valid() {
            self.release_popup();
        }
        if self.popup == 0 && !self.create_popup() {
            return;
        }
        let Some(i) = self.intent.as_ref() else {
            return;
        };
        let point = i.point;
        if let Some(s) = self.state.as_mut() {
            s.frame = Some(frame);
        }
        if !self.position_popup(point) {
            self.hide_popup();
            return;
        }
        unsafe {
            InvalidateRect(self.popup, null(), 0);
            ShowWindow(self.popup, SW_SHOWNOACTIVATE);
        }
    }
    fn create_popup(&mut self) -> bool {
        unsafe {
            if self.owner == 0 || IsWindow(self.owner) == 0 {
                return false;
            }
            let inst = GetModuleHandleW(null());
            let cls = wide(POPUP_CLASS);
            let mut wc: WNDCLASSEXW = std::mem::zeroed();
            wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
            wc.lpfnWndProc = Some(popup_wnd);
            wc.hInstance = inst;
            wc.lpszClassName = cls.as_ptr();
            if RegisterClassExW(&wc) == 0 && GetLastError() != 1410 {
                return false;
            }
            let mut state = Box::<PopupState>::default();
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                cls.as_ptr(),
                wide("Timeline preview").as_ptr(),
                WS_POPUP | WS_BORDER,
                0,
                0,
                1,
                1,
                self.owner,
                0,
                inst,
                (&mut *state as *mut PopupState).cast(),
            );
            if hwnd == 0 {
                return false;
            }
            self.popup = hwnd;
            self.state = Some(state);
            true
        }
    }
    fn position_popup(&self, point: POINT) -> bool {
        if !self.popup_valid() {
            return false;
        }
        let Some(f) = self.state.as_ref().and_then(|s| s.frame.as_ref()) else {
            return false;
        };
        let w = (f.w as i32 + 12).max(80);
        let h = f.h as i32 + 30;
        let mut x = point.x.saturating_sub(w / 2);
        let mut y = point.y.saturating_sub(h + 8);
        unsafe {
            // An offscreen owner (e.g. isolated native QA) keeps previews
            // offscreen as well; never drag its anchor onto the desktop.
            let monitor = if MonitorFromWindow(self.owner, MONITOR_DEFAULTTONULL) != 0 {
                MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST)
            } else {
                0
            };
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if monitor != 0 && GetMonitorInfoW(monitor, &mut mi) != 0 {
                x = x.clamp(mi.rcWork.left, (mi.rcWork.right - w).max(mi.rcWork.left));
                y = y.clamp(mi.rcWork.top, (mi.rcWork.bottom - h).max(mi.rcWork.top));
            }
            let mut before: RECT = std::mem::zeroed();
            if GetWindowRect(self.popup, &mut before) != 0
                && (
                    before.left,
                    before.top,
                    before.right - before.left,
                    before.bottom - before.top,
                ) == (x, y, w, h)
            {
                return true;
            }
            SetWindowPos(
                self.popup,
                HWND_TOP,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            ) != 0
        }
    }
}
impl Drop for Preview {
    fn drop(&mut self) {
        self.shutdown();
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn timestamp(ms: i64) -> String {
    let seconds = ms.max(0) / 1000;
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            (seconds / 60) % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}
unsafe fn paint_popup(hwnd: HWND, dc: HDC, state: &PopupState) {
    let mut r: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut r);
    let br = CreateSolidBrush(0x00292725);
    if br != 0 {
        FillRect(dc, &r, br);
        DeleteObject(br);
    }
    if let Some(f) = &state.frame {
        let w = f.w as i32;
        let h = f.h as i32;
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let x = (r.right - w) / 2;
        StretchDIBits(
            dc,
            x,
            4,
            w,
            h,
            0,
            0,
            w,
            h,
            f.pixels.as_ptr().cast(),
            &bi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        let old_font = SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT));
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0x00e6e4e2);
        let mut text_rect = RECT {
            left: 2,
            top: h + 5,
            right: r.right - 2,
            bottom: r.bottom - 2,
        };
        let text = wide(&timestamp(f.time_ms));
        DrawTextW(
            dc,
            text.as_ptr(),
            (text.len() - 1) as i32,
            &mut text_rect,
            DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
        );
        SelectObject(dc, old_font);
    }
}
unsafe extern "system" fn popup_wnd(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lp as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
    }
    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as LRESULT;
    }
    if msg == WM_NCHITTEST {
        return HTTRANSPARENT as LRESULT;
    }
    if msg == WM_ERASEBKGND {
        return 1;
    }
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PopupState;
    if msg == WM_PAINT {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        if !state.is_null() {
            paint_popup(hwnd, dc, &*state);
        }
        EndPaint(hwnd, &ps);
        return 0;
    }
    if msg == WM_PRINTCLIENT && !state.is_null() {
        paint_popup(hwnd, wp as HDC, &*state);
        return 0;
    }
    if msg == WM_NCDESTROY {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds_format_and_local_containers() {
        assert_eq!(fit_dims(1920, 1080, None), Some((160, 90)));
        assert_eq!(fit_dims(1080, 1920, None), Some((51, 90)));
        assert_eq!(fit_dims(640, 480, None), Some((120, 90)));
        assert_eq!(fit_dims(640, 480, Some((16, 9))), Some((160, 90)));
        assert_eq!(fit_dims(0, 0, None), None);
        assert!(aligned(160 * 4) * aligned(90) <= MAX_PLANE);
        assert!(recognized_container("avi", b"RIFF\x00\x00\x00\x00AVI "));
        assert!(!recognized_container(
            "avi",
            b"#EXTM3U\nhttps://example.invalid"
        ));
        assert!(!local_disk(Path::new(r"\\example.invalid\media\video.avi")));
        assert!(!local_disk(Path::new(r"\\.\PhysicalDrive0")));
        assert_eq!(timestamp(3661000), "1:01:01");
    }
    #[test]
    fn bounded_format_ownership() {
        // Simulate ordinary native format setup/cleanup with the same bounded
        // buffer. No third-party data or playback involved.
        let sink = Box::new(Sink::new(None));
        let root = &*sink as *const Sink as *mut c_void;
        unsafe {
            let mut opaque = root;
            let mut chroma = [0i8; 4];
            let (mut w, mut h) = (1920, 1080);
            let (mut pitch, mut lines) = (0, 0);
            assert_eq!(
                setup_format(
                    &mut opaque,
                    chroma.as_mut_ptr(),
                    &mut w,
                    &mut h,
                    &mut pitch,
                    &mut lines
                ),
                1
            );
            assert_eq!((w, h), (160, 90));
            assert!((pitch as usize) * (lines as usize) <= MAX_PLANE);
            assert_eq!(sink.format_ptr.load(Ordering::Acquire), opaque.cast());
            let mut plane = null_mut();
            assert_eq!(lock_frame(opaque, &mut plane), opaque);
            assert_eq!((plane as usize) % ALIGN, 0);
            // An overlapping setup cannot allocate another native plane.
            let mut second = root;
            assert_eq!(
                setup_format(
                    &mut second,
                    chroma.as_mut_ptr(),
                    &mut w,
                    &mut h,
                    &mut pitch,
                    &mut lines
                ),
                0
            );
            cleanup_format(opaque);
            assert!(sink.format_ptr.load(Ordering::Acquire).is_null());
            assert_eq!(sink.active_formats.load(Ordering::Acquire), 0);
            let mut third = root;
            assert_eq!(
                setup_format(
                    &mut third,
                    chroma.as_mut_ptr(),
                    &mut w,
                    &mut h,
                    &mut pitch,
                    &mut lines
                ),
                1
            );
            // Sink owns the sole remaining context if a decoder output closed
            // without calling normal cleanup (no native decoder in this test).
        }
        drop(sink);
    }
    #[test]
    fn popup_destroy_and_terminal_shutdown() {
        unsafe {
            let owner = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Synthetic thumbnail owner").as_ptr(),
                WS_OVERLAPPEDWINDOW,
                -20000,
                -20000,
                640,
                480,
                0,
                0,
                GetModuleHandleW(null()),
                null(),
            );
            assert_ne!(owner, 0);
            struct Owner(HWND);
            impl Drop for Owner {
                fn drop(&mut self) {
                    unsafe {
                        DestroyWindow(self.0);
                    }
                }
            }
            let guard = Owner(owner);
            ShowWindow(owner, SW_SHOWNA);
            let mut preview = Preview::new(owner);
            assert!(preview.create_popup());
            assert!(preview.popup_valid());
            let first = preview.popup;
            assert_ne!(DestroyWindow(first), 0);
            assert!(!preview.popup_valid());
            preview.hide();
            assert_eq!(preview.popup, 0);
            assert!(preview.state.is_none());
            assert!(preview.create_popup());
            assert!(preview.popup_valid());
            let recreated = preview.popup;
            preview.shutdown();
            assert!(preview.closed);
            assert_eq!(IsWindow(recreated), 0);
            preview.hover(
                Path::new(r"C:\PrismSyntheticNoFile.avi"),
                1000,
                10_000,
                POINT {
                    x: -19000,
                    y: -19000,
                },
                None,
            );
            preview.poll();
            assert!(
                preview.intent.is_none() && preview.worker.is_none() && preview.pending.is_none()
            );
            drop(preview);
            drop(guard);
        }
    }

    #[test]
    #[ignore = "explicit generated geometric AVI, no real media"]
    fn actual_synthetic_video() {
        let dir =
            PathBuf::from(std::env::var_os("PRISM_THUMB_FIXTURE").expect("synthetic QA directory"));
        assert!(
            dir.join(".prism-synthetic-fixtures").is_file()
                || dir.join(".prism-advanced-synthetic-fixtures").is_file(),
            "QA marker required"
        );
        let p = dir.join("long-geometric.avi");
        assert!(p.is_file());
        let cancel = AtomicBool::new(false);
        let decode_at = |target| {
            decode(
                &Key {
                    path: p.clone(),
                    target,
                    duration: 36_000,
                    aspect: None,
                },
                &cancel,
            )
            .expect("decoded native frame")
        };
        let early = decode_at(5_000);
        assert_eq!((early.w, early.h), (160, 90));
        assert!((early.time_ms - 5000).abs() < 1200);
        let late = decode_at(18_000);
        assert!((late.time_ms - 18_000).abs() < 1200);
        let center = |f: &Frame| {
            let off = ((f.h / 2 * f.w + f.w / 2) * 4) as usize;
            [f.pixels[off], f.pixels[off + 1], f.pixels[off + 2]]
        };
        let first = center(&early);
        let second = center(&late);
        eprintln!(
            "early={}ms pixel={first:?}; late={}ms pixel={second:?}",
            early.time_ms, late.time_ms
        );
        assert!(
            first[1] > first[0] && first[1] > first[2],
            "green fixture at 5s"
        );
        assert!(
            second[0] > second[1] && second[2] > second[1],
            "violet fixture at 18s"
        );
        // Same known synthetic fixture but a materially different requested
        // duration: do not show a clamped, misleading preview.
        assert!(decode(
            &Key {
                path: p.clone(),
                target: 5000,
                duration: 900_000,
                aspect: None
            },
            &cancel
        )
        .is_none());
        cancel.store(true, Ordering::Release);
        assert!(decode(
            &Key {
                path: p,
                target: 5_000,
                duration: 36_000,
                aspect: None
            },
            &cancel
        )
        .is_none());
    }
}

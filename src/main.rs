#![windows_subsystem = "windows"]
mod artwork;
mod engine;
mod files;
mod native_controls;
mod queue;
mod session;
mod settings;
mod theme;
mod thumbnail;
mod ui;
mod video_surface;
use artwork::Artwork;
use engine::{Engine, Metadata, Status};
use native_controls::Controls;
use queue::Queue;
use session::{AutoHide, LoopRange};
use settings::{Settings, ShortcutAction};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    ptr::null,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};
use thumbnail::Preview;
use ui::{Action, Layout, View};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{
            DRAWITEMSTRUCT, NMHDR, TBM_GETRANGEMAX, TBM_GETRANGEMIN, TBM_SETPOS, TB_BOTTOM,
            TB_ENDTRACK, TB_LINEDOWN, TB_LINEUP, TB_PAGEDOWN, TB_PAGEUP, TB_THUMBPOSITION,
            TB_THUMBTRACK, TB_TOP,
        },
        Input::KeyboardAndMouse::*,
        Shell::DragAcceptFiles,
        WindowsAndMessaging::*,
    },
};
#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(
        hwnd: HWND,
        attr: u32,
        value: *const std::ffi::c_void,
        size: u32,
    ) -> i32;
}
const NAME: &str = "Prism Player";
const TIMER: usize = 1;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn coords(l: LPARAM) -> (i32, i32) {
    ((l as u16 as i16) as i32, ((l >> 16) as u16 as i16) as i32)
}
fn name(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into_owned()
}
fn media_format(p: &Path) -> String {
    p.extension()
        .and_then(|v| v.to_str())
        .unwrap_or("Media")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(12)
        .collect::<String>()
        .to_ascii_uppercase()
}
fn merge_tag(target: &mut String, value: String) -> bool {
    let clean: String = value
        .chars()
        .filter(|c| !c.is_control())
        .take(256)
        .collect();
    if clean.trim().is_empty() || *target == clean {
        false
    } else {
        *target = clean;
        true
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum WindowMode {
    Normal,
    Music,
    PictureInPicture,
}
#[derive(Clone, Default)]
struct TrackTuning {
    audio: Option<i32>,
    subtitle: Option<i32>,
    subtitle_file: Option<PathBuf>,
    audio_delay: i64,
    subtitle_delay: i64,
}
struct LoopRestart {
    range: LoopRange,
    aspect: Option<String>,
    crop: Option<String>,
    zoom: f32,
    tracks: TrackTuning,
    requires_video: bool,
    ready_deadline: Instant,
}
struct App {
    hwnd: HWND,
    video: HWND,
    controls: Controls,
    engine: Option<Engine>,
    queue: Queue,
    layout: Layout,
    current: Option<PathBuf>,
    title: String,
    message: String,
    snapshot: Status,
    fullscreen: bool,
    placement: Option<WINDOWPLACEMENT>,
    old_style: isize,
    volume: i32,
    muted: bool,
    rate: f32,
    repeat: bool,
    autoplay: bool,
    active: bool,
    video_visible: bool,
    started: Option<Instant>,
    drag: Action,
    metadata: Metadata,
    metadata_polls: usize,
    format: String,
    audio_only: bool,
    known_audio: bool,
    artwork: Option<Artwork>,
    artwork_generation: u64,
    artwork_job: Option<(u64, Receiver<Option<Artwork>>)>,
    artwork_pending: Option<(u64, PathBuf)>,
    seek_preview: Option<i64>,
    seek_capture_seen: bool,
    equalizer: Option<u32>,
    settings: Settings,
    profile: Option<PathBuf>,
    mode: WindowMode,
    compact_placement: Option<WINDOWPLACEMENT>,
    always_on_top: bool,
    auto_hide: AutoHide,
    preview: Preview,
    loop_range: LoopRange,
    pending_loop_restart: Option<LoopRestart>,
    track_tuning: TrackTuning,
    aspect: Option<String>,
    crop: Option<String>,
    zoom: f32,
    current_resume_identity: Option<String>,
    resume_checked: bool,
    resume_pending: Option<(i64, Instant)>,
    resume_suppressed: bool,
    last_resume_save: Instant,
}
impl App {
    unsafe fn new(
        hwnd: HWND,
        video: HWND,
        controls: Controls,
        settings: Settings,
        profile: Option<PathBuf>,
    ) -> Self {
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut r);
        let always_on_top = settings.always_on_top;
        Self {
            hwnd,
            video,
            controls,
            engine: None,
            queue: Queue::default(),
            layout: ui::layout(r.right, r.bottom),
            current: None,
            title: "Prism Player".into(),
            message: "Ready".into(),
            snapshot: Status::default(),
            fullscreen: false,
            placement: None,
            old_style: 0,
            volume: 75,
            muted: false,
            rate: 1.0,
            repeat: false,
            autoplay: true,
            active: false,
            video_visible: false,
            started: None,
            drag: Action::None,
            metadata: Metadata::default(),
            metadata_polls: 0,
            format: String::new(),
            audio_only: false,
            known_audio: false,
            artwork: None,
            artwork_generation: 0,
            artwork_job: None,
            artwork_pending: None,
            seek_preview: None,
            seek_capture_seen: false,
            equalizer: None,
            settings,
            profile,
            mode: WindowMode::Normal,
            compact_placement: None,
            always_on_top,
            auto_hide: AutoHide::new(),
            preview: Preview::new(hwnd),
            loop_range: LoopRange::default(),
            pending_loop_restart: None,
            track_tuning: TrackTuning::default(),
            aspect: None,
            crop: None,
            zoom: 0.0,
            current_resume_identity: None,
            resume_checked: false,
            resume_pending: None,
            resume_suppressed: false,
            last_resume_save: Instant::now(),
        }
    }
    fn sync_controls(&self) {
        let playing = self.active && matches!(self.snapshot.state, 1 | 2 | 3);
        let previous = self.queue.index.is_some_and(|i| i > 0);
        let next = self
            .queue
            .index
            .is_some_and(|i| i + 1 < self.queue.paths.len());
        self.controls.sync(
            playing,
            self.muted,
            self.fullscreen,
            self.active,
            self.snapshot.seekable,
            self.seek_preview.unwrap_or(self.snapshot.time),
            self.snapshot.duration,
            self.volume,
            self.seek_preview.is_some(),
            previous,
            next,
        );
    }
    unsafe fn redraw(&self) {
        self.sync_controls();
        InvalidateRect(self.hwnd, null(), 0);
    }
    unsafe fn resize(&mut self) {
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(self.hwnd, &mut r);
        self.layout = ui::layout_mode(
            r.right.max(1),
            r.bottom.max(1),
            !self.auto_hide.hidden,
            self.mode != WindowMode::Normal,
        );
        video_surface::resize(self.video, self.layout.video);
        self.controls.resize(&self.layout);
        self.redraw();
    }
    unsafe fn set_video(&mut self, show: bool) {
        if show != self.video_visible {
            self.video_visible = show;
            video_surface::set_visible(self.video, show);
            self.redraw();
        }
    }
    fn ensure_engine(&mut self) -> Result<(), String> {
        if self.engine.is_none() {
            self.engine = Some(Engine::new(self.video)?);
        }
        Ok(())
    }
    fn reset_song(&mut self) {
        self.metadata = Metadata::default();
        self.metadata_polls = 0;
        self.format.clear();
        self.audio_only = false;
        self.known_audio = false;
        self.artwork_generation = self.artwork_generation.wrapping_add(1);
        self.artwork_pending = None;
        self.artwork = None;
        self.seek_preview = None;
        self.seek_capture_seen = false;
        self.loop_range.clear();
        self.pending_loop_restart = None;
        self.track_tuning = TrackTuning::default();
        self.aspect = None;
        self.crop = None;
        self.zoom = 0.0;
        self.current_resume_identity = None;
        self.resume_checked = false;
        self.resume_pending = None;
        self.resume_suppressed = false;
        self.preview.hide();
    }
    fn accept_artwork(&mut self, generation: u64, value: Option<Artwork>) -> bool {
        if generation != self.artwork_generation
            || !self.active
            || !self.known_audio
            || self.video_visible
        {
            return false;
        }
        if let Some(value) = value {
            self.artwork = Some(value);
            true
        } else {
            false
        }
    }
    fn launch_artwork(&mut self) {
        if self.artwork_job.is_some() {
            return;
        }
        if let Some((generation, path)) = self.artwork_pending.take() {
            let (send, recv) = mpsc::sync_channel(1);
            if std::thread::Builder::new()
                .name("prism-cover".into())
                .spawn(move || {
                    let _ = send.send(artwork::load(&path));
                })
                .is_ok()
            {
                self.artwork_job = Some((generation, recv));
            }
        }
    }
    unsafe fn poll_artwork(&mut self) {
        let ready = self
            .artwork_job
            .as_ref()
            .and_then(|(g, r)| match r.try_recv() {
                Ok(value) => Some((*g, value)),
                Err(TryRecvError::Disconnected) => Some((*g, None)),
                Err(TryRecvError::Empty) => None,
            });
        if let Some((generation, value)) = ready {
            self.artwork_job = None;
            if self.accept_artwork(generation, value) {
                self.redraw();
            }
        }
        self.launch_artwork();
    }
    fn display_title(&self) -> &str {
        if self.audio_only && !self.metadata.title.is_empty() {
            &self.metadata.title
        } else {
            &self.title
        }
    }
    unsafe fn cancel_drag(&mut self) {
        self.drag = Action::None;
        self.seek_preview = None;
        self.seek_capture_seen = false;
        let capture = GetCapture();
        if capture == self.hwnd || capture == self.controls.seek || capture == self.controls.volume
        {
            ReleaseCapture();
        }
    }
    unsafe fn start(&mut self, p: PathBuf) {
        self.save_resume();
        self.preview.hide();
        self.reveal_footer();
        self.last_resume_save = Instant::now();
        self.active = false;
        self.started = None;
        self.cancel_drag();
        self.reset_song();
        self.set_video(false);
        self.snapshot = Status::default();
        self.title = name(&p);
        self.format = media_format(&p);
        self.known_audio = files::is_audio(&p);
        SetWindowTextW(
            self.hwnd,
            wide(&format!("{NAME} — {}", self.title)).as_ptr(),
        );
        self.current_resume_identity = settings::resume_identity(&p);
        self.current = Some(p.clone());
        self.message = "Opening media…".into();
        let res = self.ensure_engine().and_then(|_| {
            let e = self.engine.as_mut().unwrap();
            e.stop();
            e.set_volume(self.volume);
            e.set_mute(self.muted);
            e.set_rate(self.rate);
            e.open(&p)?;
            e.set_volume(self.volume);
            e.set_mute(self.muted);
            e.set_rate(self.rate);
            Ok(())
        });
        match res {
            Ok(()) => {
                self.active = true;
                self.started = Some(Instant::now());
                self.message = "Opening media…".into();
                if self.known_audio {
                    self.artwork_pending = Some((self.artwork_generation, p));
                    self.launch_artwork();
                }
            }
            Err(err) => {
                if let Some(e) = self.engine.as_mut() {
                    e.stop();
                }
                self.message = format!("Could not play: {err}");
            }
        }
        self.redraw();
    }
    unsafe fn ingest(&mut self, paths: Vec<PathBuf>, append: bool) {
        if paths.is_empty() {
            return;
        }
        let was_empty = self.queue.paths.is_empty();
        if append {
            self.queue.add(paths);
        } else {
            self.queue.replace(paths);
        }

        if !append || was_empty {
            if let Some(p) = self.queue.current() {
                self.start(p)
            }
        } else {
            self.message = format!("{} items in queue", self.queue.paths.len());
            self.redraw();
        }
    }
    unsafe fn open_picker(&mut self, append: bool) {
        match files::pick_media(self.hwnd) {
            Ok(p) => self.ingest(p, append),
            Err(e) => {
                self.message = e;
            }
        }
        self.redraw();
    }
    unsafe fn stop(&mut self) {
        self.save_resume();
        self.preview.hide();
        self.reveal_footer();
        self.active = false;
        self.started = None;
        self.cancel_drag();
        self.reset_song();
        if let Some(e) = self.engine.as_mut() {
            e.stop();
        }
        self.snapshot = Status::default();
        self.set_video(false);
        self.message = "Stopped".into();
        self.redraw();
    }
    unsafe fn play_pause(&mut self) {
        self.reveal_footer();
        self.preview.hide();
        if self.active {
            if let Some(e) = self.engine.as_mut() {
                e.toggle_pause();
            }
        } else if let Some(p) = self.queue.current() {
            self.start(p)
        } else {
            self.open_picker(false)
        }
    }
    unsafe fn next(&mut self, forward: bool) {
        let p = if forward {
            self.queue.next()
        } else {
            self.queue.prev()
        };
        if let Some(p) = p {
            self.start(p)
        } else {
            self.message = if forward {
                "End of queue"
            } else {
                "Start of queue"
            }
            .into();
            self.redraw();
        }
    }
    unsafe fn tick(&mut self) {
        self.poll_artwork();
        if self.seek_capture_seen
            && self.seek_preview.is_some()
            && GetCapture() != self.controls.seek
        {
            self.seek_capture_seen = false;
            self.drag = Action::None;
            self.seek_preview = None;
            self.redraw();
        }
        if !self.active {
            self.poll_auto_hide();
            self.poll_preview();
            return;
        }
        if let Some(e) = self.engine.as_ref() {
            let prior_duration = self.snapshot.duration;
            let previously_video = self.video_visible;
            let s = e.status();
            let show = e.video_outputs() > 0 && !matches!(s.state, 0 | 5 | 6 | 7);
            let settled = self
                .started
                .is_some_and(|t| t.elapsed() > Duration::from_secs(3))
                || matches!(self.snapshot.state, 3 | 4);
            let audio_only = self.known_audio && !show && matches!(s.state, 3 | 4);
            let thresholds = [300u128, 1500, 4000];
            let metadata = if matches!(s.state, 3 | 4)
                && self.metadata_polls < thresholds.len()
                && self
                    .started
                    .is_some_and(|t| t.elapsed().as_millis() >= thresholds[self.metadata_polls])
            {
                self.metadata_polls += 1;
                Some(e.metadata())
            } else {
                None
            };
            let song_changed = audio_only != self.audio_only;
            self.audio_only = audio_only;
            let mut tags_changed = false;
            if let Some(meta) = metadata {
                tags_changed |= merge_tag(&mut self.metadata.title, meta.title);
                tags_changed |= merge_tag(&mut self.metadata.artist, meta.artist);
                tags_changed |= merge_tag(&mut self.metadata.album, meta.album);
                tags_changed |= merge_tag(&mut self.metadata.genre, meta.genre);
            }
            if show && self.artwork.is_some() {
                self.artwork = None;
            }
            self.set_video(show);
            let state_changed = s.state != self.snapshot.state
                || s.duration != self.snapshot.duration
                || s.seekable != self.snapshot.seekable;
            let changed = s.time / 250 != self.snapshot.time / 250
                || s.duration != self.snapshot.duration
                || s.state != self.snapshot.state
                || s.seekable != self.snapshot.seekable
                || s.volume != self.snapshot.volume
                || s.muted != self.snapshot.muted
                || (s.rate - self.snapshot.rate).abs() > 0.01;
            self.snapshot = s;
            self.finish_resume_attempt(self.snapshot.time);
            let restart_ready = self.pending_loop_restart.as_ref().is_some_and(|restart| {
                !restart.requires_video
                    || self.video_visible
                    || Instant::now() >= restart.ready_deadline
            });
            if restart_ready
                && self.snapshot.seekable
                && self.snapshot.duration > 0
                && matches!(self.snapshot.state, 3 | 4)
            {
                if let Some(restart) = self.pending_loop_restart.take() {
                    if let Some(target) = restart.range.restart_target(self.snapshot.duration) {
                        self.restore_loop_tuning(&restart);
                        self.seek(target);
                        self.loop_range = restart.range;
                    }
                }
            }
            if matches!(self.snapshot.state, 3 | 4)
                && self.video_visible
                && self.snapshot.seekable
                && self.snapshot.duration > 0
                && !self.resume_checked
            {
                self.resume_checked = true;
                if self.settings.resume_enabled && !self.resume_suppressed {
                    if let Some(position) = self
                        .current_resume_identity
                        .as_deref()
                        .filter(|identity| {
                            self.current
                                .as_ref()
                                .and_then(|p| settings::resume_identity(p))
                                .as_deref()
                                == Some(*identity)
                        })
                        .and_then(|identity| {
                            self.settings
                                .resume_position_identity(identity, self.snapshot.duration)
                        })
                    {
                        if position > 0 {
                            self.seek(position);
                            self.resume_pending = Some((position, Instant::now()));
                            self.message = "Resuming previous position".into();
                        }
                    }
                }
            }
            if self.snapshot.seekable && self.seek_preview.is_none() {
                if let Some(target) = self.loop_range.target(
                    self.snapshot.time,
                    self.snapshot.duration,
                    self.snapshot.state == 3,
                ) {
                    self.seek(target);
                }
            }
            if self.snapshot.state == 3
                && self.last_resume_save.elapsed() >= Duration::from_secs(12)
            {
                self.save_resume();
            }
            self.poll_auto_hide();
            self.poll_preview();
            if self.snapshot.state == 5 && settled {
                self.active = false;
                self.started = None;
                self.cancel_drag();
                self.reset_song();
                self.set_video(false);
                self.message = "Stopped".into();
                self.redraw();
                return;
            }
            if self.snapshot.state == 7 {
                self.active = false;
                self.cancel_drag();
                self.reset_song();
                self.set_video(false);
                if let Some(e) = self.engine.as_mut() {
                    e.stop();
                }
                self.message = "Playback failed. Format, codec or file may be unsupported.".into();
                self.redraw();
                return;
            }
            if self.snapshot.state == 6 {
                // A poll delayed past B (fast playback or a native modal menu)
                // may encounter Ended before seeing the loop boundary. Reopen
                // this same local item and seek A once the new decoder is ready.
                let duration = self.snapshot.duration.max(prior_duration);
                let restart = self
                    .loop_range
                    .restart_target(duration)
                    .map(|_| LoopRestart {
                        range: std::mem::take(&mut self.loop_range),
                        aspect: self.aspect.clone(),
                        crop: self.crop.clone(),
                        zoom: self.zoom,
                        tracks: self.track_tuning.clone(),
                        requires_video: previously_video
                            || self.aspect.is_some()
                            || self.crop.is_some()
                            || self.zoom != 0.0,
                        ready_deadline: Instant::now() + Duration::from_secs(3),
                    });
                self.forget_completed();
                self.reveal_footer();
                self.active = false;
                self.cancel_drag();
                self.reset_song();
                self.set_video(false);
                if let Some(range) = restart {
                    if let Some(path) = self.current.clone() {
                        self.start(path);
                        if self.active {
                            self.pending_loop_restart = Some(range);
                            self.resume_checked = true;
                        }
                        return;
                    }
                }
                if self.repeat {
                    if let Some(p) = self.queue.current() {
                        self.start(p);
                        return;
                    }
                }
                if self.autoplay {
                    if let Some(p) = self.queue.next() {
                        self.start(p);
                        return;
                    }
                }
                if let Some(e) = self.engine.as_mut() {
                    e.stop();
                }
                self.message = "Playback complete".into();
                self.redraw();
                return;
            }
            if changed || song_changed || tags_changed {
                self.message = match self.snapshot.state {
                    0 => "Preparing media",
                    1 => "Opening media…",
                    2 => "Buffering…",
                    3 => "Playing",
                    4 => "Paused",
                    5 => "Stopped",
                    _ => "Ready",
                }
                .into();
                if !state_changed
                    && !song_changed
                    && !tags_changed
                    && (self.video_visible || self.audio_only)
                {
                    self.sync_controls();
                    InvalidateRect(self.hwnd, &self.layout.footer, 0);
                } else {
                    self.redraw();
                }
            }
        }
    }
    unsafe fn seek(&mut self, ms: i64) {
        self.preview.hide();
        if self.active && self.snapshot.seekable && self.snapshot.duration > 0 {
            let ms = ms.clamp(0, self.snapshot.duration);
            if let Some(e) = self.engine.as_mut() {
                e.seek(ms);
                self.resume_checked = true;
                self.resume_pending = None;
                self.snapshot.time = ms;
                self.redraw();
            }
        }
    }
    unsafe fn slider_scroll(&mut self, source: HWND, code: u32) {
        self.preview.hide();
        self.reveal_footer();
        match self.controls.slider_action(source) {
            Some(Action::Volume) => {
                let position = self.controls.slider_position(source);
                if position != self.volume {
                    self.set_volume(position);
                }
            }
            Some(Action::Seek) => {
                if !self.active || !self.snapshot.seekable || self.snapshot.duration <= 0 {
                    self.seek_preview = None;
                    self.drag = Action::None;
                    self.seek_capture_seen = false;
                    self.redraw();
                    return;
                }
                let ms = self.controls.seek_ms(self.snapshot.duration);
                match code {
                    TB_THUMBTRACK => {
                        self.drag = Action::Seek;
                        self.seek_preview = Some(ms);
                        self.seek_capture_seen |= GetCapture() == source;
                        InvalidateRect(self.hwnd, &self.layout.footer, 0);
                    }
                    TB_THUMBPOSITION => {
                        self.drag = Action::None;
                        self.seek_preview = None;
                        self.seek_capture_seen = false;
                        self.seek(ms);
                    }
                    TB_ENDTRACK => {
                        self.seek_capture_seen = false;
                        if self.seek_preview.take().is_some() {
                            self.drag = Action::None;
                            self.seek(ms);
                        }
                    }
                    TB_LINEUP | TB_LINEDOWN | TB_PAGEUP | TB_PAGEDOWN | TB_TOP | TB_BOTTOM => {
                        self.drag = Action::None;
                        self.seek_preview = None;
                        self.seek_capture_seen = false;
                        self.seek(ms);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    unsafe fn focus_next(&self, previous: bool) {
        let current = GetFocus();
        let from = if IsChild(self.hwnd, current) != 0 {
            current
        } else {
            0
        };
        let next = GetNextDlgTabItem(self.hwnd, from, previous as i32);
        if next != 0 {
            SetFocus(next);
        }
    }
    fn is_native_control(&self, hwnd: HWND) -> bool {
        self.controls.slider_action(hwnd).is_some()
            || [
                Action::Open,
                Action::Prev,
                Action::PlayPause,
                Action::Stop,
                Action::Next,
                Action::Mute,
                Action::Fullscreen,
                Action::Settings,
            ]
            .into_iter()
            .any(|a| self.controls.button_hwnd(a) == Some(hwnd))
    }
    unsafe fn set_volume(&mut self, vol: i32) {
        self.volume = vol.clamp(0, 100);
        self.muted = false;
        if let Some(e) = self.engine.as_mut() {
            e.set_volume(self.volume);
            e.set_mute(false)
        }
        self.redraw();
    }
    unsafe fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        if let Some(e) = self.engine.as_mut() {
            e.set_mute(self.muted);
        }
        self.redraw();
    }
    fn save_preferences(&mut self) {
        if let Err(e) = self.settings.save(self.profile.as_deref()) {
            self.message = format!("Could not save settings: {e}");
        }
    }
    fn finish_resume_attempt(&mut self, time: i64) -> bool {
        let Some((target, at)) = self.resume_pending else {
            return true;
        };
        let elapsed = at.elapsed();
        // Compare decoder time, not the optimistic slider position. A user
        // closing immediately during an asynchronous seek keeps the prior
        // checkpoint instead of replacing it with a spurious start position.
        if session::resume_seek_confirmed(target, time, elapsed, self.rate) {
            self.resume_pending = None;
            true
        } else {
            if elapsed >= Duration::from_secs(4) {
                self.resume_pending = None;
            }
            false
        }
    }
    fn save_resume(&mut self) {
        self.last_resume_save = Instant::now();
        if !self.settings.resume_enabled || self.resume_suppressed || !self.active {
            return;
        }
        let Some(engine) = self.engine.as_ref() else {
            return;
        };
        // Native popup menus and file pickers run a modal loop, during which
        // our controller timer can't borrow App. Always query the actual
        // engine when a switch/close/stop persists the current position.
        let status = engine.status();
        let is_video = self.video_visible || engine.video_outputs() > 0;
        if status.state == 6 {
            self.forget_completed();
            return;
        }
        if !self.resume_checked
            || !is_video
            || !status.seekable
            || !matches!(status.state, 3 | 4)
            || status.duration <= 0
        {
            return;
        }
        if !self.finish_resume_attempt(status.time) {
            return;
        }
        if let Some(identity) = self.current_resume_identity.as_deref() {
            // Never attach an old decoder's timestamp to a replacement file
            // that happened to appear at the same path during playback.
            if self
                .current
                .as_ref()
                .and_then(|p| settings::resume_identity(p))
                .as_deref()
                == Some(identity)
            {
                self.settings
                    .remember_identity(identity, status.time, status.duration);
                self.save_preferences();
            }
        }
    }
    fn forget_completed(&mut self) {
        if self.settings.resume_enabled {
            if let Some(identity) = self.current_resume_identity.as_deref() {
                self.settings.forget_identity(identity);
                self.save_preferences();
            }
        }
    }
    unsafe fn reveal_footer(&mut self) {
        if self.auto_hide.reveal(Instant::now()) {
            self.resize();
        }
    }
    unsafe fn poll_auto_hide(&mut self) {
        let now = Instant::now();
        let eligible = self.settings.auto_hide_fullscreen
            && self.fullscreen
            && self.mode == WindowMode::Normal
            && self.active
            && self.video_visible
            && self.snapshot.state == 3
            && IsIconic(self.hwnd) == 0;
        let mut screen: POINT = std::mem::zeroed();
        let exists = GetCursorPos(&mut screen) != 0;
        let mut client = screen;
        ScreenToClient(self.hwnd, &mut client);
        let inside = exists
            && client.x >= 0
            && client.y >= 0
            && client.x < self.layout.client.right
            && client.y < self.layout.client.bottom;
        let footer_hover = inside && !self.auto_hide.hidden && client.y >= self.layout.footer.top;
        let hold =
            footer_hover || self.seek_preview.is_some() || self.is_native_control(GetCapture());
        if self.auto_hide.observe(
            now,
            eligible,
            exists.then_some((screen.x, screen.y)),
            inside,
            hold,
        ) {
            self.preview.hide();
            self.resize();
        }
    }
    unsafe fn poll_preview(&mut self) {
        if !self.settings.thumbnails
            || !self.active
            || !self.video_visible
            || !self.snapshot.seekable
            || self.snapshot.duration <= 0
            || self.auto_hide.hidden
            || self.seek_preview.is_some()
            || IsIconic(self.hwnd) != 0
            || GetForegroundWindow() != self.hwnd
        {
            self.preview.hide();
            self.preview.poll();
            return;
        }
        let mut pt: POINT = std::mem::zeroed();
        let mut rect: RECT = std::mem::zeroed();
        if GetCursorPos(&mut pt) == 0
            || GetWindowRect(self.controls.seek, &mut rect) == 0
            || pt.x < rect.left
            || pt.x >= rect.right
            || pt.y < rect.top
            || pt.y >= rect.bottom
        {
            self.preview.hide();
            self.preview.poll();
            return;
        }
        if let Some(path) = self.current.as_ref() {
            let width = (rect.right - rect.left - 16).max(1);
            let fraction = ((pt.x - rect.left - 8) as f64 / width as f64).clamp(0.0, 1.0);
            let position = (fraction * self.snapshot.duration as f64) as i64;
            let aspect = self.engine.as_ref().and_then(|e| e.video_size());
            self.preview.hover(
                path,
                position,
                self.snapshot.duration,
                POINT {
                    x: pt.x,
                    y: rect.top,
                },
                aspect,
            );
        } else {
            self.preview.hide();
        }
        self.preview.poll();
    }
    unsafe fn qa_offscreen_origin(&self) -> Option<(i32, i32)> {
        if !self
            .profile
            .as_ref()
            .and_then(|p| p.parent())
            .is_some_and(|p| p.join(".prism-synthetic-fixtures").is_file())
        {
            return None;
        }
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(self.hwnd, &mut r) == 0 {
            return None;
        }
        if r.left < -1000 && r.top < -1000 {
            Some((r.left, r.top))
        } else {
            None
        }
    }
    unsafe fn restore_placement(&self, placement: &WINDOWPLACEMENT) {
        // Win32 SetWindowPlacement deliberately brings off-screen rectangles back
        // to the nearest monitor. Keep an explicitly marked synthetic QA window
        // parked; normal user windows retain normal native placement restoration.
        if let Some((x, y)) = self.qa_offscreen_origin() {
            let r = placement.rcNormalPosition;
            SetWindowPos(
                self.hwnd,
                0,
                x,
                y,
                (r.right - r.left).max(1),
                (r.bottom - r.top).max(1),
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        } else {
            SetWindowPlacement(self.hwnd, placement);
        }
    }
    unsafe fn set_mode_prop(&self) {
        let key = wide("PrismWindowMode");
        match self.mode {
            WindowMode::Normal => {
                RemovePropW(self.hwnd, key.as_ptr());
            }
            WindowMode::Music => {
                SetPropW(self.hwnd, key.as_ptr(), 1);
            }
            WindowMode::PictureInPicture => {
                SetPropW(self.hwnd, key.as_ptr(), 2);
            }
        }
    }
    unsafe fn apply_topmost(&self) {
        let top = self.always_on_top || self.mode != WindowMode::Normal;
        SetWindowPos(
            self.hwnd,
            if top { HWND_TOPMOST } else { HWND_NOTOPMOST },
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
    unsafe fn set_mode(&mut self, requested: WindowMode) {
        self.preview.hide();
        self.reveal_footer();
        if self.fullscreen {
            self.fullscreen();
        }
        let requested = if requested == self.mode {
            WindowMode::Normal
        } else {
            requested
        };
        if self.mode != WindowMode::Normal {
            self.mode = WindowMode::Normal;
            self.set_mode_prop();
            if let Some(p) = self.compact_placement.take() {
                self.restore_placement(&p);
            }
        }
        if requested != WindowMode::Normal {
            let mut placement: WINDOWPLACEMENT = std::mem::zeroed();
            placement.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            if GetWindowPlacement(self.hwnd, &mut placement) == 0 {
                return;
            }
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(
                MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
                &mut mi,
            ) == 0
            {
                return;
            }
            self.compact_placement = Some(placement);
            let offscreen = self.qa_offscreen_origin();
            self.mode = requested;
            self.set_mode_prop();
            // Keep the native window controls/title bar; one live player, no second decoder.
            ShowWindow(
                self.hwnd,
                if offscreen.is_some() {
                    SW_SHOWNOACTIVATE
                } else {
                    SW_RESTORE
                },
            );
            let r = mi.rcWork;
            let (w, h) = if requested == WindowMode::Music {
                (560, 260)
            } else {
                (640, 380)
            };
            let w = w.min((r.right - r.left - 20).max(480));
            let h = h.min((r.bottom - r.top - 20).max(220));
            let (x, y) = offscreen.unwrap_or((r.right - w - 12, r.bottom - h - 12));
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
        self.apply_topmost();
        self.resize();
    }
    unsafe fn apply_theme(&mut self) {
        theme::set(theme::Theme {
            mode: if self.settings.light_theme {
                theme::Mode::Light
            } else {
                theme::Mode::Dark
            },
            accent: self.settings.accent,
        });
        let dark: i32 = (!self.settings.light_theme) as i32;
        DwmSetWindowAttribute(self.hwnd, 20, (&dark as *const i32).cast(), 4);
        self.controls.redraw_theme();
        self.redraw();
        self.save_preferences();
    }
    unsafe fn fullscreen(&mut self) {
        self.preview.hide();
        self.reveal_footer();
        if !self.fullscreen {
            if self.mode != WindowMode::Normal {
                self.set_mode(WindowMode::Normal);
            }
            if self.qa_offscreen_origin().is_none() {
                SetFocus(self.hwnd);
            }
            let mut p: WINDOWPLACEMENT = std::mem::zeroed();
            p.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            if GetWindowPlacement(self.hwnd, &mut p) == 0 {
                return;
            }
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(
                MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
                &mut mi,
            ) == 0
            {
                return;
            }
            self.old_style = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
            self.placement = Some(p);
            self.fullscreen = true;
            SetWindowLongPtrW(
                self.hwnd,
                GWL_STYLE,
                (self.old_style & !(WS_OVERLAPPEDWINDOW as isize)) | (WS_POPUP as isize),
            );
            let r = mi.rcMonitor;
            let (x, y) = self.qa_offscreen_origin().unwrap_or((r.left, r.top));
            SetWindowPos(
                self.hwnd,
                HWND_TOP,
                x,
                y,
                r.right - r.left,
                r.bottom - r.top,
                SWP_FRAMECHANGED | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
            );
        } else {
            self.fullscreen = false;
            SetWindowLongPtrW(self.hwnd, GWL_STYLE, self.old_style);
            if let Some(p) = self.placement.take() {
                self.restore_placement(&p);
            }
            SetWindowPos(
                self.hwnd,
                0,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER,
            );
        }
        self.apply_topmost();
        self.resize();
    }
    unsafe fn build_popup(items: &[(u32, String, bool)]) -> HMENU {
        let menu = CreatePopupMenu();
        if menu == 0 {
            return 0;
        }
        for (id, text, checked) in items {
            let w = wide(text);
            if AppendMenuW(
                menu,
                MF_STRING | if *checked { MF_CHECKED } else { 0 },
                *id as usize,
                w.as_ptr(),
            ) == 0
            {
                DestroyMenu(menu);
                return 0;
            }
        }
        menu
    }
    unsafe fn submenu(&mut self, items: &[(u32, String, bool)], anchor: RECT) -> u32 {
        let menu = Self::build_popup(items);
        if menu == 0 {
            self.message = "Unable to open media menu".into();
            self.redraw();
            return 0;
        }
        let mut pt = POINT {
            x: anchor.right,
            y: anchor.top,
        };
        ClientToScreen(self.hwnd, &mut pt);
        let res = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_RIGHTALIGN,
            pt.x,
            pt.y,
            0,
            self.hwnd,
            null(),
        );
        DestroyMenu(menu);
        res as u32
    }
    unsafe fn speed_menu(&mut self) {
        let rates = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0];
        let menu: Vec<_> = rates
            .iter()
            .enumerate()
            .map(|(i, r)| {
                (
                    (i + 1) as u32,
                    format!("{r}×"),
                    (self.rate - *r).abs() < 0.01,
                )
            })
            .collect();
        let v = self.submenu(&menu, self.layout.settings);
        if v > 0 && v as usize <= rates.len() {
            self.rate = rates[v as usize - 1];
            if let Some(e) = self.engine.as_mut() {
                e.set_rate(self.rate);
            }
            self.redraw();
        }
    }
    unsafe fn tracks_menu(&mut self, subtitle: bool) {
        let tracks = match self.engine.as_ref() {
            Some(e) => {
                if subtitle {
                    e.subtitle_tracks()
                } else {
                    e.audio_tracks()
                }
            }
            None => vec![],
        };
        let selected = self.engine.as_ref().map(|e| {
            if subtitle {
                e.subtitle_track()
            } else {
                e.audio_track()
            }
        });
        let mut items: Vec<_> = tracks
            .iter()
            .enumerate()
            .map(|(i, (id, name))| {
                (
                    (i + 1) as u32,
                    name.replace('&', "&&"),
                    selected == Some(*id),
                )
            })
            .collect();
        if subtitle {
            items.push((10000, "Load local subtitle…".into(), false));
        }
        if items.is_empty() {
            self.message = "No audio tracks available".into();
            self.redraw();
            return;
        }
        let cmd = self.submenu(&items, self.layout.settings);
        if cmd == 10000 {
            if !self.active {
                self.message = "Open media before adding subtitles.".into();
            } else {
                match files::pick_subtitle(self.hwnd) {
                    Ok(Some(p)) => {
                        if let Some(e) = self.engine.as_mut() {
                            self.message = match e.add_subtitle(&p) {
                                Ok(()) => {
                                    self.track_tuning.subtitle_file = Some(p);
                                    self.track_tuning.subtitle = None;
                                    "Subtitle loaded".into()
                                }
                                Err(e) => e,
                            }
                        }
                    }
                    Ok(None) => {}
                    Err(e) => self.message = e,
                }
            }
        } else if cmd > 0 && cmd as usize <= tracks.len() {
            if let Some(e) = self.engine.as_mut() {
                let id = tracks[cmd as usize - 1].0;
                let ok = if subtitle {
                    e.set_subtitle_track(id)
                } else {
                    e.set_audio_track(id)
                };
                if !ok {
                    self.message = "Track could not be selected".into()
                } else if subtitle {
                    self.track_tuning.subtitle = Some(id);
                } else {
                    self.track_tuning.audio = Some(id);
                }
            }
        }
        self.redraw();
    }
    unsafe fn equalizer_menu(&mut self) {
        if let Err(e) = self.ensure_engine() {
            self.message = e;
            self.redraw();
            return;
        }
        let presets = self
            .engine
            .as_ref()
            .map(|e| e.equalizer_presets())
            .unwrap_or_default();
        let mut items = vec![(1, "Off (Original sound)".into(), self.equalizer.is_none())];
        items.extend(presets.iter().enumerate().map(|(i, (id, name))| {
            (
                (i + 2) as u32,
                name.replace('&', "&&"),
                self.equalizer == Some(*id),
            )
        }));
        let cmd = self.submenu(&items, self.layout.settings);
        if cmd == 0 {
            return;
        }
        let selected = if cmd == 1 {
            None
        } else if let Some((id, _)) = presets.get(cmd as usize - 2) {
            Some(*id)
        } else {
            return;
        };
        if let Err(err) = self.apply_equalizer(selected) {
            self.message = err;
            self.redraw();
        }
    }
    unsafe fn apply_equalizer(&mut self, selected: Option<u32>) -> Result<(), String> {
        self.ensure_engine()?;
        self.engine
            .as_mut()
            .ok_or("Playback engine unavailable")?
            .set_equalizer(selected)?;
        self.equalizer = selected;
        self.message = if selected.is_some() {
            "Equalizer preset applied"
        } else {
            "Equalizer off"
        }
        .into();
        self.redraw();
        Ok(())
    }
    unsafe fn media_info(&mut self) {
        if self.current.is_none() {
            self.message = "Open media to view its information".into();
            self.redraw();
            return;
        }
        let fallback = |s: &str| {
            if s.is_empty() {
                "Unknown".to_owned()
            } else {
                s.to_owned()
            }
        };
        let title = self.display_title();
        let duration = self.snapshot.duration.max(0) / 1000;
        let s=wide(&format!("File: {}\nTitle: {}\nArtist: {}\nAlbum: {}\nGenre: {}\nFormat: {}\nDuration: {}:{:02}\n\nPlayback uses the installed local LibVLC decoder.",self.title,title,fallback(&self.metadata.artist),fallback(&self.metadata.album),fallback(&self.metadata.genre),fallback(&self.format),duration/60,duration%60));
        MessageBoxW(
            self.hwnd,
            s.as_ptr(),
            wide("Media information").as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
    unsafe fn video_menu(&mut self) {
        let items = vec![
            (1, "Aspect ratio...".into(), false),
            (2, "Crop ratio...".into(), false),
            (3, "Zoom...".into(), false),
        ];
        match self.submenu(&items, self.layout.settings) {
            1 => self.ratio_menu(false),
            2 => self.ratio_menu(true),
            3 => self.zoom_menu(),
            _ => {}
        }
    }
    unsafe fn ratio_menu(&mut self, crop: bool) {
        if !self.video_visible || !self.active {
            self.message = "Play a video before adjusting its display".into();
            self.redraw();
            return;
        }
        let ratios = [
            "1:1", "4:3", "5:4", "16:9", "16:10", "21:9", "221:100", "235:100", "239:100",
        ];
        let current = if crop { &self.crop } else { &self.aspect };
        let mut items = vec![(1, "Original / Auto".into(), current.is_none())];
        items.extend(ratios.iter().enumerate().map(|(i, r)| {
            (
                (i + 2) as u32,
                r.to_string(),
                current.as_deref() == Some(*r),
            )
        }));
        let cmd = self.submenu(&items, self.layout.settings);
        if cmd == 0 {
            return;
        }
        let value = if cmd == 1 {
            None
        } else if let Some(r) = ratios.get(cmd as usize - 2) {
            Some(*r)
        } else {
            return;
        };
        if let Err(e) = self.set_ratio(crop, value) {
            self.message = e;
            self.redraw();
        }
    }
    unsafe fn set_ratio(&mut self, crop: bool, value: Option<&str>) -> Result<(), String> {
        let engine = self.engine.as_mut().ok_or("Open a video first")?;
        if crop {
            engine.set_crop(value)?;
            self.crop = value.map(str::to_owned);
        } else {
            engine.set_aspect_ratio(value)?;
            self.aspect = value.map(str::to_owned);
        }
        self.message = if crop {
            "Crop requested"
        } else {
            "Aspect requested"
        }
        .into();
        self.redraw();
        Ok(())
    }
    unsafe fn zoom_menu(&mut self) {
        let values = [0.0, 1.0, 1.25, 1.5, 2.0];
        let menu: Vec<_> = values
            .iter()
            .enumerate()
            .map(|(i, v)| {
                (
                    (i + 1) as u32,
                    if *v == 0.0 {
                        "Fit to window".into()
                    } else {
                        format!("{v}x native pixel scale")
                    },
                    (self.zoom - v).abs() < 0.01,
                )
            })
            .collect();
        let cmd = self.submenu(&menu, self.layout.settings);
        if cmd > 0 {
            if let Some(v) = values.get(cmd as usize - 1) {
                if let Err(err) = self.set_zoom(*v) {
                    self.message = err;
                    self.redraw();
                }
            }
        }
    }
    unsafe fn set_zoom(&mut self, value: f32) -> Result<(), String> {
        self.engine
            .as_mut()
            .ok_or("Open a video first")?
            .set_zoom(value)?;
        self.zoom = value;
        self.message = "Zoom requested".into();
        self.redraw();
        Ok(())
    }
    unsafe fn sync_menu(&mut self) {
        let (audio, sub) = self
            .engine
            .as_ref()
            .map(|e| (e.audio_delay_ms(), e.subtitle_delay_ms()))
            .unwrap_or((0, 0));
        let items = vec![
            (1, format!("Audio +100 ms (now {audio:+} ms)"), false),
            (2, "Audio -100 ms".into(), false),
            (3, "Reset audio delay".into(), false),
            (4, format!("Subtitles +100 ms (now {sub:+} ms)"), false),
            (5, "Subtitles -100 ms".into(), false),
            (6, "Reset subtitle delay".into(), false),
        ];
        let cmd = self.submenu(&items, self.layout.settings);
        let change = match cmd {
            1 => Some((false, audio.saturating_add(100))),
            2 => Some((false, audio.saturating_sub(100))),
            3 => Some((false, 0)),
            4 => Some((true, sub.saturating_add(100))),
            5 => Some((true, sub.saturating_sub(100))),
            6 => Some((true, 0)),
            _ => None,
        };
        if let Some((subtitle, value)) = change {
            if let Err(e) = self.set_delay(subtitle, value) {
                self.message = e;
                self.redraw();
            }
        }
    }
    unsafe fn set_delay(&mut self, subtitle: bool, ms: i64) -> Result<(), String> {
        let ms = ms.clamp(-60_000, 60_000);
        let e = self.engine.as_mut().ok_or("Open media first")?;
        if subtitle {
            e.set_subtitle_delay_ms(ms)?;
            self.track_tuning.subtitle_delay = ms;
        } else {
            e.set_audio_delay_ms(ms)?;
            self.track_tuning.audio_delay = ms;
        }
        self.message = format!(
            "{} delay {ms:+} ms",
            if subtitle { "Subtitle" } else { "Audio" }
        );
        self.redraw();
        Ok(())
    }
    fn restore_loop_tuning(&mut self, restart: &LoopRestart) {
        let Some(e) = self.engine.as_mut() else {
            return;
        };
        let mut incomplete = false;
        if let Some(value) = restart.aspect.as_deref() {
            if e.set_aspect_ratio(Some(value)).is_ok() {
                self.aspect = Some(value.into());
            } else {
                incomplete = true;
            }
        }
        if let Some(value) = restart.crop.as_deref() {
            if e.set_crop(Some(value)).is_ok() {
                self.crop = Some(value.into());
            } else {
                incomplete = true;
            }
        }
        if restart.zoom != 0.0 {
            if e.set_zoom(restart.zoom).is_ok() {
                self.zoom = restart.zoom;
            } else {
                incomplete = true;
            }
        }
        if let Some(file) = restart.tracks.subtitle_file.as_ref() {
            if e.add_subtitle(file).is_ok() {
                self.track_tuning.subtitle_file = Some(file.clone());
            } else {
                incomplete = true;
            }
        }
        if let Some(id) = restart.tracks.audio {
            if e.set_audio_track(id) {
                self.track_tuning.audio = Some(id);
            } else {
                incomplete = true;
            }
        }
        if let Some(id) = restart.tracks.subtitle {
            if e.set_subtitle_track(id) {
                self.track_tuning.subtitle = Some(id);
            } else {
                incomplete = true;
            }
        }
        if restart.tracks.audio_delay != 0 {
            if e.set_audio_delay_ms(restart.tracks.audio_delay).is_ok() {
                self.track_tuning.audio_delay = restart.tracks.audio_delay;
            } else {
                incomplete = true;
            }
        }
        if restart.tracks.subtitle_delay != 0 {
            if e.set_subtitle_delay_ms(restart.tracks.subtitle_delay)
                .is_ok()
            {
                self.track_tuning.subtitle_delay = restart.tracks.subtitle_delay;
            } else {
                incomplete = true;
            }
        }
        if incomplete {
            self.message =
                "A-B loop restarted; some media adjustments could not be restored".into();
        }
    }
    unsafe fn step_frame(&mut self) {
        self.preview.hide();
        self.reveal_footer();
        self.message = match self.engine.as_mut() {
            Some(e) => match e.next_frame() {
                Ok(()) => "Next frame requested".into(),
                Err(e) => e,
            },
            None => "Open a video first".into(),
        };
        self.redraw();
    }
    unsafe fn mark_loop(&mut self, end: bool) {
        if !self.active || !self.snapshot.seekable || self.snapshot.duration <= 0 {
            self.message = "Open seekable media first".into();
        } else {
            let result = if end {
                self.loop_range
                    .mark_b(self.snapshot.time, self.snapshot.duration)
            } else {
                self.loop_range
                    .mark_a(self.snapshot.time, self.snapshot.duration)
            };
            self.message = match result {
                Ok(()) => if end {
                    "A-B loop active"
                } else {
                    "Loop start marked"
                }
                .into(),
                Err(e) => e.into(),
            };
        }
        self.redraw();
    }
    unsafe fn clear_loop(&mut self) {
        self.loop_range.clear();
        self.pending_loop_restart = None;
        self.message = "A-B loop cleared".into();
        self.redraw();
    }
    unsafe fn loop_menu(&mut self) {
        let timestamp = |time: Option<i64>| {
            time.map(|ms| format!("{:.1}s", ms as f64 / 1000.0))
                .unwrap_or_else(|| "not set".into())
        };
        let items = vec![
            (
                1,
                format!("Set A at current time ({})", timestamp(self.loop_range.a)),
                false,
            ),
            (
                2,
                format!("Set B at current time ({})", timestamp(self.loop_range.b)),
                false,
            ),
            (3, "Clear A-B loop".into(), false),
        ];
        match self.submenu(&items, self.layout.settings) {
            1 => self.mark_loop(false),
            2 => self.mark_loop(true),
            3 => self.clear_loop(),
            _ => {}
        }
    }
    unsafe fn set_theme_mode(&mut self, light: bool) {
        let old_default = if self.settings.light_theme {
            theme::Theme::light().accent
        } else {
            theme::Theme::dark().accent
        };
        if self.settings.accent == old_default {
            self.settings.accent = if light {
                theme::Theme::light().accent
            } else {
                theme::Theme::dark().accent
            };
        }
        self.settings.light_theme = light;
        self.apply_theme();
    }
    unsafe fn theme_menu(&mut self) {
        let items = vec![
            (1, "Dark".into(), !self.settings.light_theme),
            (2, "Light".into(), self.settings.light_theme),
            (3, "Custom accent color...".into(), false),
            (4, "Reset accent".into(), false),
        ];
        match self.submenu(&items, self.layout.settings) {
            1 => {
                self.set_theme_mode(false);
            }
            2 => {
                self.set_theme_mode(true);
            }
            3 => {
                if let Some(accent) = theme::choose_accent(self.hwnd, self.settings.accent) {
                    self.settings.accent = accent;
                    self.apply_theme();
                }
            }
            4 => {
                self.settings.accent = if self.settings.light_theme {
                    theme::Theme::light().accent
                } else {
                    theme::Theme::dark().accent
                };
                self.apply_theme();
            }
            _ => {}
        }
    }
    unsafe fn edit_keybindings(&mut self) {
        if let Some(bindings) = settings::edit_shortcuts(self.hwnd, &self.settings.shortcuts) {
            self.settings.shortcuts = bindings;
            self.message = "Keyboard shortcuts saved".into();
            self.save_preferences();
            self.redraw();
        }
    }
    fn main_menu_items(&self) -> Vec<(u32, String, bool)> {
        vec![
            (
                10,
                format!(
                    "Open file(s)...\t{}",
                    self.settings.shortcuts.label(ShortcutAction::Open)
                ),
                false,
            ),
            (
                11,
                format!(
                    "Add files...\t{}",
                    self.settings.shortcuts.label(ShortcutAction::Add)
                ),
                false,
            ),
            (
                12,
                format!(
                    "Play playlist item...\t{}",
                    self.settings.shortcuts.label(ShortcutAction::Playlist)
                ),
                false,
            ),
            (17, "Remove current playlist item".into(), false),
            (18, "Clear playlist".into(), false),
            (13, "Playback speed...".into(), false),
            (14, "Audio track...".into(), false),
            (15, "Subtitles...".into(), false),
            (19, "Audio equalizer...".into(), false),
            (20, "Media information...".into(), false),
            (
                30,
                "Compact music mode".into(),
                self.mode == WindowMode::Music,
            ),
            (
                31,
                "Picture-in-picture mode".into(),
                self.mode == WindowMode::PictureInPicture,
            ),
            (
                32,
                "Always on top (normal window)".into(),
                self.always_on_top,
            ),
            (37, "Video display...".into(), false),
            (38, "Audio & subtitle synchronization...".into(), false),
            (39, "Next video frame".into(), false),
            (40, "A-B loop...".into(), self.loop_range.b.is_some()),
            (41, "Appearance...".into(), false),
            (42, "Customize shortcuts...".into(), false),
            (
                33,
                "Hide controls in fullscreen".into(),
                self.settings.auto_hide_fullscreen,
            ),
            (34, "Timeline thumbnails".into(), self.settings.thumbnails),
            (
                35,
                "Resume video position".into(),
                self.settings.resume_enabled,
            ),
            (36, "Clear saved resume positions".into(), false),
            (
                16,
                if self.fullscreen {
                    "Exit fullscreen\tEsc".into()
                } else {
                    format!(
                        "Fullscreen\t{}",
                        self.settings.shortcuts.label(ShortcutAction::Fullscreen)
                    )
                },
                false,
            ),
            (1, "Automatically play next item".into(), self.autoplay),
            (2, "Repeat current item".into(), self.repeat),
            (3, "Keyboard shortcuts...".into(), false),
            (4, "About Prism Player...".into(), false),
        ]
    }
    unsafe fn playlist_menu(&mut self) {
        if self.queue.paths.is_empty() {
            self.message = "Open or add media first".into();
            self.redraw();
            return;
        }
        let items: Vec<_> = self
            .queue
            .labels()
            .into_iter()
            .enumerate()
            .map(|(i, label)| {
                let filename: String = label.chars().take(100).collect();
                (
                    (i + 1) as u32,
                    format!("{}. {}", i + 1, filename.replace('&', "&&")),
                    self.queue.index == Some(i),
                )
            })
            .collect();
        let cmd = self.submenu(&items, self.layout.settings);
        if cmd > 0 {
            if let Some(p) = self.queue.select(cmd as usize - 1) {
                self.start(p)
            }
        }
    }
    unsafe fn settings(&mut self) {
        self.reveal_footer();
        self.settings_at(self.layout.settings)
    }
    unsafe fn settings_at(&mut self, anchor: RECT) {
        self.preview.hide();
        self.reveal_footer();
        let options = self.main_menu_items();
        let cmd = self.submenu(&options, anchor);
        self.dispatch_main_menu(cmd);
    }
    unsafe fn dispatch_main_menu(&mut self, cmd: u32) {
        match cmd {
            10 => self.open_picker(false),
            11 => self.open_picker(true),
            12 => self.playlist_menu(),
            13 => self.speed_menu(),
            14 => self.tracks_menu(false),
            15 => self.tracks_menu(true),
            16 => self.fullscreen(),
            19 => self.equalizer_menu(),
            20 => self.media_info(),
            30 => self.set_mode(WindowMode::Music),
            31 => self.set_mode(WindowMode::PictureInPicture),
            32 => {
                self.always_on_top = !self.always_on_top;
                self.settings.always_on_top = self.always_on_top;
                self.apply_topmost();
                self.save_preferences();
            }
            33 => {
                self.settings.auto_hide_fullscreen = !self.settings.auto_hide_fullscreen;
                self.reveal_footer();
                self.save_preferences();
            }
            34 => {
                self.settings.thumbnails = !self.settings.thumbnails;
                self.preview.hide();
                self.save_preferences();
            }
            35 => {
                self.settings.resume_enabled = !self.settings.resume_enabled;
                self.resume_checked = true;
                self.resume_pending = None;
                self.save_preferences();
            }
            36 => {
                self.settings.clear_resume();
                self.resume_suppressed = true;
                self.resume_pending = None;
                self.resume_checked = true;
                self.message = "Saved resume positions cleared".into();
                self.save_preferences();
            }
            37 => self.video_menu(),
            38 => self.sync_menu(),
            39 => self.step_frame(),
            40 => self.loop_menu(),
            41 => self.theme_menu(),
            42 => self.edit_keybindings(),
            1 => self.autoplay = !self.autoplay,
            2 => self.repeat = !self.repeat,
            17 => {
                if let Some(i) = self.queue.index {
                    self.action(Action::RemoveRow(i), 0);
                    self.message = "Removed item from playlist".into()
                }
            }
            18 => {
                self.stop();
                self.queue.replace(vec![]);
                self.current = None;
                self.title = NAME.into();
                SetWindowTextW(self.hwnd, wide(NAME).as_ptr());
                self.message = "Playlist cleared".into()
            }
            3 => {
                let mut summary = String::new();
                for action in [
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
                ] {
                    summary.push_str(&format!(
                        "{} - {}\n",
                        self.settings.shortcuts.label(action),
                        action.name()
                    ));
                }
                summary.push_str(
                    "Tab / Shift+Tab - Move focus\nEscape - Leave fullscreen or compact mode",
                );
                let s = wide(&summary);
                MessageBoxW(
                    self.hwnd,
                    s.as_ptr(),
                    wide("Keyboard shortcuts").as_ptr(),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
            4 => {
                let s=wide("Prism Player 0.2.2\nA native Rust personal media player.\nPlayback uses the installed VideoLAN LibVLC 3 engine.\nLocal files only; format and codec support depends on that engine.\nNo account, online library or built-in telemetry.");
                MessageBoxW(
                    self.hwnd,
                    s.as_ptr(),
                    wide(NAME).as_ptr(),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
            _ => {}
        }
        self.redraw();
    }

    unsafe fn action(&mut self, a: Action, _x: i32) {
        match a {
            Action::Open => self.open_picker(false),
            Action::Prev => self.next(false),
            Action::PlayPause => self.play_pause(),
            Action::Stop => self.stop(),
            Action::Next => self.next(true),
            Action::Fullscreen => self.fullscreen(),
            Action::Mute => self.toggle_mute(),
            Action::Settings => self.settings(),
            Action::Seek | Action::Volume => {} // only actual TRACKBAR notifications may adjust these controls
            Action::RemoveRow(i) => {
                let current = self.queue.index == Some(i);
                if current {
                    self.stop();
                    self.current = None;
                    self.title = NAME.into();
                    SetWindowTextW(self.hwnd, wide(NAME).as_ptr());
                }
                self.queue.remove(i);
                self.redraw();
            }
            Action::None => {}
        }
    }
    unsafe fn key(&mut self, key: u32) {
        self.reveal_footer();
        let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
        let shift = GetKeyState(VK_SHIFT as i32) < 0;
        let alt = GetKeyState(VK_MENU as i32) < 0;
        if key == VK_TAB as u32 && !ctrl && !alt {
            self.focus_next(shift);
            return;
        }
        if key == VK_ESCAPE as u32 {
            if self.fullscreen {
                self.fullscreen()
            } else if self.mode != WindowMode::Normal {
                self.set_mode(WindowMode::Normal)
            }
            return;
        }
        if key == VK_APPS as u32 || (shift && key == VK_F10 as u32) {
            self.settings();
            return;
        }
        if let Some(action) = self.settings.shortcuts.resolve(key, ctrl, shift, alt) {
            self.shortcut(action);
        }
    }
    unsafe fn shortcut(&mut self, action: ShortcutAction) {
        match action {
            ShortcutAction::Open => self.open_picker(false),
            ShortcutAction::Add => self.open_picker(true),
            ShortcutAction::Playlist => self.playlist_menu(),
            ShortcutAction::Settings => self.settings(),
            ShortcutAction::PlayPause => self.play_pause(),
            ShortcutAction::Stop => self.stop(),
            ShortcutAction::Prev => self.next(false),
            ShortcutAction::Next => self.next(true),
            ShortcutAction::SeekBack => self.seek(self.snapshot.time.saturating_sub(5000)),
            ShortcutAction::SeekForward => self.seek(self.snapshot.time.saturating_add(5000)),
            ShortcutAction::VolumeUp => self.set_volume(self.volume + 5),
            ShortcutAction::VolumeDown => self.set_volume(self.volume - 5),
            ShortcutAction::Mute => self.toggle_mute(),
            ShortcutAction::Fullscreen => self.fullscreen(),
            ShortcutAction::FrameStep => self.step_frame(),
            ShortcutAction::LoopStart => self.mark_loop(false),
            ShortcutAction::LoopEnd => self.mark_loop(true),
            ShortcutAction::ClearLoop => self.clear_loop(),
            ShortcutAction::MiniPlayer => self.set_mode(WindowMode::Music),
            ShortcutAction::PictureInPicture => self.set_mode(WindowMode::PictureInPicture),
            ShortcutAction::AlwaysOnTop => self.dispatch_main_menu(32),
        }
    }

    unsafe fn paint(&self, dc: HDC) {
        let v = View {
            video_visible: self.video_visible,
            title: self.display_title(),
            artist: &self.metadata.artist,
            album: &self.metadata.album,
            format: &self.format,
            artwork: self.artwork.as_ref(),
            seeking: self.seek_preview.is_some(),
            audio_only: self.audio_only,
            status: &self.message,
            playing: self.active && matches!(self.snapshot.state, 1 | 2 | 3),
            active: self.active,
            time: self.seek_preview.unwrap_or(self.snapshot.time).max(0),
            duration: self.snapshot.duration.max(0),
            volume: self.volume,
            muted: self.muted,
            rate: self.rate,
        };
        let r = self.layout.client;
        let mut clip: RECT = std::mem::zeroed();
        if GetClipBox(dc, &mut clip) == 0 {
            clip = r;
        }
        clip.left = clip.left.max(r.left);
        clip.top = clip.top.max(r.top);
        clip.right = clip.right.min(r.right);
        clip.bottom = clip.bottom.min(r.bottom);
        let w = clip.right - clip.left;
        let h = clip.bottom - clip.top;
        if w <= 0 || h <= 0 {
            return;
        }
        let mem = CreateCompatibleDC(dc);
        if mem != 0 {
            let bmp = CreateCompatibleBitmap(dc, w, h);
            if bmp != 0 {
                let old = SelectObject(mem, bmp);
                SetViewportOrgEx(mem, -clip.left, -clip.top, std::ptr::null_mut());
                ui::paint(mem, &self.layout, &v);
                BitBlt(
                    dc, clip.left, clip.top, w, h, mem, clip.left, clip.top, SRCCOPY,
                );
                SelectObject(mem, old);
                DeleteObject(bmp);
                DeleteDC(mem);
                return;
            }
            DeleteDC(mem);
        }
        ui::paint(dc, &self.layout, &v);
    }
}
unsafe extern "system" fn wnd(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Native controls may request drawing during CreateWindow/MoveWindow or sync.
    // These callbacks work from the actual control's state with no App borrow.
    if msg == WM_DRAWITEM && lp != 0 {
        let item = &*(lp as *const DRAWITEMSTRUCT);
        if item.hwndItem != 0
            && GetParent(item.hwndItem) == hwnd
            && Controls::draw_item_unbound(item)
        {
            return 1;
        }
    }
    if msg == WM_NOTIFY && lp != 0 {
        let hdr = lp as *const NMHDR;
        if (*hdr).hwndFrom != 0 && GetParent((*hdr).hwndFrom) == hwnd {
            if let Some(result) = Controls::notify_unbound(hdr) {
                return result;
            }
        }
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<App>;
    if msg == WM_CLOSE {
        if !ptr.is_null() {
            if let Ok(mut a) = (*ptr).try_borrow_mut() {
                a.stop();
                a.preview.shutdown();
                a.engine.take();
            } else {
                // A native popup/file dialog may dispatch WM_CLOSE while App
                // is borrowed. Remember it; don't lose the user's close or
                // repost repeatedly into the same modal loop.
                SetPropW(hwnd, wide("PrismClosePending").as_ptr(), 1);
                EndMenu();
                return 0;
            }
        }
        DestroyWindow(hwnd);
        return 0;
    }
    if msg == WM_DESTROY {
        KillTimer(hwnd, TIMER);
        RemovePropW(hwnd, wide("PrismWindowMode").as_ptr());
        RemovePropW(hwnd, wide("PrismClosePending").as_ptr());
        DragAcceptFiles(hwnd, 0);
        PostQuitMessage(0);
        return 0;
    }
    if msg == WM_NCDESTROY && !ptr.is_null() {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        drop(Box::from_raw(ptr));
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    if msg == WM_ERASEBKGND {
        return 1;
    }
    if msg == WM_GETMINMAXINFO {
        let m = &mut *(lp as *mut MINMAXINFO);
        let mode = match GetPropW(hwnd, wide("PrismWindowMode").as_ptr()) {
            1 => WindowMode::Music,
            2 => WindowMode::PictureInPicture,
            _ => WindowMode::Normal,
        };
        let (w, h) = match mode {
            WindowMode::Normal => (760, 490),
            WindowMode::Music => (480, 220),
            WindowMode::PictureInPicture => (480, 320),
        };
        m.ptMinTrackSize.x = w;
        m.ptMinTrackSize.y = h;
        return 0;
    }
    if msg == WM_PRINTCLIENT {
        if !ptr.is_null() {
            if let Ok(a) = (*ptr).try_borrow() {
                a.paint(wp as HDC);
            }
        }
        return 0;
    }
    if msg == WM_PAINT {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        if !ptr.is_null() {
            if let Ok(a) = (*ptr).try_borrow() {
                a.paint(dc);
            }
        }
        EndPaint(hwnd, &ps);
        return 0;
    }
    if !ptr.is_null() {
        if let Ok(mut a) = (*ptr).try_borrow_mut() {
            match msg {
                WM_ACTIVATE => {
                    if (wp & 0xffff) as u32 == WA_INACTIVE {
                        a.preview.hide();
                    }
                    return DefWindowProcW(hwnd, msg, wp, lp);
                }
                WM_SIZE => {
                    if wp != SIZE_MINIMIZED as usize {
                        a.resize();
                    } else {
                        a.preview.hide();
                    }
                    return 0;
                }
                WM_TIMER if wp == TIMER => {
                    a.tick();
                    return 0;
                }
                WM_COMMAND => {
                    let id = (wp & 0xffff) as u32;
                    let notification = ((wp >> 16) & 0xffff) as u32;
                    if notification == BN_CLICKED && lp != 0 {
                        if let Some(action) = Controls::button_action(id) {
                            if a.controls.button_hwnd(action) == Some(lp as HWND) {
                                a.action(action, 0);
                                return 0;
                            }
                        }
                    }
                }
                WM_HSCROLL => {
                    if lp != 0 && a.controls.slider_action(lp as HWND).is_some() {
                        a.slider_scroll(lp as HWND, (wp & 0xffff) as u32);
                        return 0;
                    }
                }
                WM_LBUTTONDOWN => {
                    a.reveal_footer();
                    SetFocus(hwnd);
                    return 0;
                }
                WM_LBUTTONDBLCLK => {
                    let (x, y) = coords(lp);
                    let r = a.layout.video;
                    if x >= r.left && x < r.right && y >= r.top && y < r.bottom {
                        a.fullscreen();
                    }
                    return 0;
                }
                WM_MOUSEWHEEL => {
                    let delta = (wp >> 16) as u16 as i16;
                    if delta != 0 {
                        let vol = a.volume + if delta > 0 { 5 } else { -5 };
                        a.set_volume(vol)
                    }
                    return 0;
                }
                WM_CONTEXTMENU => {
                    if lp == -1 {
                        a.settings();
                    } else {
                        let (x, y) = coords(lp);
                        let mut p = POINT { x, y };
                        ScreenToClient(hwnd, &mut p);
                        let anchor = RECT {
                            left: p.x,
                            top: p.y,
                            right: p.x,
                            bottom: p.y,
                        };
                        a.settings_at(anchor);
                    }
                    return 0;
                }
                WM_KEYDOWN => {
                    a.key(wp as u32);
                    return 0;
                }
                WM_SYSKEYDOWN => {
                    if a.settings
                        .shortcuts
                        .resolve(
                            wp as u32,
                            GetKeyState(VK_CONTROL as i32) < 0,
                            GetKeyState(VK_SHIFT as i32) < 0,
                            GetKeyState(VK_MENU as i32) < 0,
                        )
                        .is_some()
                    {
                        a.key(wp as u32);
                        return 0;
                    }
                }
                WM_DROPFILES => {
                    let p = files::drop_paths(wp as isize);
                    match files::expand_paths(p) {
                        Ok(p) => a.ingest(p, false),
                        Err(e) => {
                            a.message = e;
                            a.redraw()
                        }
                    }
                    return 0;
                }
                _ => {}
            }
        }
    }
    // A reentrant native file dialog cannot mutate the borrowed app. Release a dropped handle if needed.
    if msg == WM_DROPFILES {
        let _ = files::drop_paths(wp as isize);
        return 0;
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}
unsafe fn create(settings: Settings, profile: Option<PathBuf>) -> Result<(HWND, HWND), String> {
    let inst = GetModuleHandleW(null());
    let cls = wide("PrismNativePlayer");
    let ico = LoadIconW(inst, 1usize as *const u16);
    let mut wc: WNDCLASSEXW = std::mem::zeroed();
    wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
    wc.style = CS_DBLCLKS;
    wc.lpfnWndProc = Some(wnd);
    wc.hInstance = inst;
    wc.hCursor = LoadCursorW(0, IDC_ARROW);
    wc.hIcon = ico;
    wc.hIconSm = ico;
    wc.lpszClassName = cls.as_ptr();
    if RegisterClassExW(&wc) == 0 {
        return Err("Could not register Prism window".into());
    }
    let screenw = GetSystemMetrics(SM_CXSCREEN);
    let screenh = GetSystemMetrics(SM_CYSCREEN);
    let w = 1180.min(screenw - 40).max(760);
    let h = 740.min(screenh - 100).max(490);
    let hwnd = CreateWindowExW(
        0,
        cls.as_ptr(),
        wide(NAME).as_ptr(),
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        (screenw - w) / 2,
        (screenh - h) / 2,
        w,
        h,
        0,
        0,
        inst,
        null(),
    );
    if hwnd == 0 {
        return Err("Could not create Prism window".into());
    }
    theme::set(theme::Theme {
        mode: if settings.light_theme {
            theme::Mode::Light
        } else {
            theme::Mode::Dark
        },
        accent: settings.accent,
    });
    let dark: i32 = (!settings.light_theme) as i32;
    DwmSetWindowAttribute(hwnd, 20, (&dark as *const i32).cast(), 4);
    let video = match video_surface::create(hwnd, inst) {
        Ok(v) => v,
        Err(e) => {
            DestroyWindow(hwnd);
            return Err(e);
        }
    };
    let controls = match Controls::new(hwnd) {
        Ok(v) => v,
        Err(e) => {
            DestroyWindow(hwnd);
            return Err(e);
        }
    };
    let a = Box::new(RefCell::new(App::new(
        hwnd, video, controls, settings, profile,
    )));
    let ptr = Box::into_raw(a);
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
    (*ptr).borrow().apply_topmost();
    DragAcceptFiles(hwnd, 1);
    SetTimer(hwnd, TIMER, 200, None);
    Ok((hwnd, video))
}
unsafe fn pump() {
    let mut m: MSG = std::mem::zeroed();
    while PeekMessageW(&mut m, 0, 0, 0, PM_REMOVE) != 0 {
        if m.message != WM_QUIT {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}
unsafe fn wait_for(mut f: impl FnMut() -> bool, secs: u64) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        pump();
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    false
}

unsafe fn capture_frame(a: &App, path: &Path) -> Result<(), String> {
    let w = a.layout.client.right;
    let h = a.layout.client.bottom;
    if w < 1 || h < 1 || w > 4096 || h > 4096 {
        return Err("Invalid frame dimensions".into());
    }
    let screen = GetDC(a.hwnd);
    if screen == 0 {
        return Err("Could not get drawing DC".into());
    }
    let dc = CreateCompatibleDC(screen);
    let bmp = CreateCompatibleBitmap(screen, w, h);
    ReleaseDC(a.hwnd, screen);
    if dc == 0 || bmp == 0 {
        if bmp != 0 {
            DeleteObject(bmp);
        }
        if dc != 0 {
            DeleteDC(dc);
        }
        return Err("Could not allocate frame".into());
    }
    let old = SelectObject(dc, bmp);
    a.paint(dc);
    // Compose only actual native control client paint, never capture a fake video frame.
    for child in [
        Action::Open,
        Action::Prev,
        Action::PlayPause,
        Action::Stop,
        Action::Next,
        Action::Mute,
        Action::Fullscreen,
        Action::Settings,
    ]
    .into_iter()
    .filter_map(|x| a.controls.button_hwnd(x))
    .chain([a.controls.seek, a.controls.volume])
    {
        if IsWindowVisible(child) == 0 {
            continue;
        }
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(child, &mut r) == 0 {
            continue;
        }
        let mut pt = POINT {
            x: r.left,
            y: r.top,
        };
        ScreenToClient(a.hwnd, &mut pt);
        let saved = SaveDC(dc);
        if saved != 0 {
            SetViewportOrgEx(dc, pt.x, pt.y, std::ptr::null_mut());
            IntersectClipRect(dc, 0, 0, r.right - r.left, r.bottom - r.top);
            SendMessageW(child, WM_PRINTCLIENT, dc as WPARAM, PRF_CLIENT as LPARAM);
            RestoreDC(dc, saved);
        }
    }
    SelectObject(dc, old);
    let mut info: BITMAPINFO = std::mem::zeroed();
    info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let count = GetDIBits(
        dc,
        bmp,
        0,
        h as u32,
        pixels.as_mut_ptr().cast(),
        &mut info,
        DIB_RGB_COLORS,
    );
    DeleteObject(bmp);
    DeleteDC(dc);
    if count != h
        || pixels
            .chunks_exact(4)
            .all(|p| p[0] == 0 && p[1] == 0 && p[2] == 0)
    {
        return Err("Native frame capture was blank".into());
    }
    for p in pixels.chunks_exact_mut(4) {
        p[3] = 255;
    }
    let mut file = Vec::with_capacity(54 + pixels.len());
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&((54 + pixels.len()) as u32).to_le_bytes());
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(&54u32.to_le_bytes());
    file.extend_from_slice(&40u32.to_le_bytes());
    file.extend_from_slice(&w.to_le_bytes());
    file.extend_from_slice(&h.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&32u16.to_le_bytes());
    file.extend_from_slice(&0u32.to_le_bytes());
    file.extend_from_slice(&(pixels.len() as u32).to_le_bytes());
    file.extend_from_slice(&[0; 16]);
    file.extend_from_slice(&pixels);
    std::fs::write(path, file).map_err(|e| e.to_string())
}
unsafe fn click_button(cell: &RefCell<App>, action: Action) -> Result<(), String> {
    let button = cell
        .borrow()
        .controls
        .button_hwnd(action)
        .ok_or("Native button unavailable")?;
    if IsWindowEnabled(button) == 0 {
        return Err(format!("Native button disabled: {action:?}"));
    }
    SendMessageW(button, BM_CLICK, 0, 0);
    Ok(())
}
unsafe fn native_control_checks(a: &App) -> Result<(), String> {
    let class_name = |h: HWND| {
        let mut b = [0u16; 80];
        let n = GetClassNameW(h, b.as_mut_ptr(), b.len() as i32);
        String::from_utf16_lossy(&b[..n.max(0) as usize])
    };
    let controls = [
        (101, Action::Open),
        (102, Action::Prev),
        (103, Action::PlayPause),
        (104, Action::Stop),
        (105, Action::Next),
        (106, Action::Mute),
        (107, Action::Fullscreen),
        (108, Action::Settings),
    ];
    for (id, action) in controls {
        let h = a
            .controls
            .button_hwnd(action)
            .ok_or("Missing native BUTTON window")?;
        if GetParent(h) != a.hwnd
            || GetDlgCtrlID(h) != id
            || !class_name(h).eq_ignore_ascii_case("Button")
            || GetWindowLongPtrW(h, GWL_STYLE) & WS_TABSTOP as isize == 0
            || IsWindowVisible(h) == 0
        {
            return Err(format!(
                "Native BUTTON ID {id} class/style/parent/visibility mismatch"
            ));
        }
    }
    for (id, h, max) in [(201, a.controls.seek, 10000), (202, a.controls.volume, 100)] {
        if GetParent(h) != a.hwnd
            || GetDlgCtrlID(h) != id
            || !class_name(h).eq_ignore_ascii_case("msctls_trackbar32")
            || GetWindowLongPtrW(h, GWL_STYLE) & WS_TABSTOP as isize == 0
            || IsWindowVisible(h) == 0
            || SendMessageW(h, TBM_GETRANGEMIN, 0, 0) != 0
            || SendMessageW(h, TBM_GETRANGEMAX, 0, 0) != max
        {
            return Err(format!(
                "Native TRACKBAR ID {id} class/style/parent/range mismatch"
            ));
        }
    }
    let first = GetNextDlgTabItem(a.hwnd, 0, 0);
    if first == 0 || !a.is_native_control(first) || IsWindowEnabled(first) == 0 {
        return Err("No usable native tab focus target".into());
    }
    let next = GetNextDlgTabItem(a.hwnd, first, 0);
    if next == 0 || next == first || !a.is_native_control(next) || IsWindowEnabled(next) == 0 {
        return Err("Native Tab cycle did not reach another control".into());
    }
    if IsWindowEnabled(a.controls.seek) != 0 {
        return Err("Idle seek control should be disabled".into());
    }
    Ok(())
}
unsafe fn native_app_checks(hwnd: HWND, dir: &Path) -> Result<Vec<String>, String> {
    let cell = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<App>);
    {
        let mut a = cell.borrow_mut();
        a.resize();
        a.set_video(false);
        native_control_checks(&a)?;
        capture_frame(&a, &dir.join("render-idle.bmp"))?;
    }
    // Native mute must not move the remembered slider or change its value.
    let mute = cell
        .borrow()
        .controls
        .button_hwnd(Action::Mute)
        .ok_or("Missing mute control")?;
    let volume = cell.borrow().controls.volume;
    let initial_volume = cell.borrow().volume;
    SendMessageW(mute, BM_CLICK, 0, 0);
    {
        let a = cell.borrow();
        if !a.muted
            || a.volume != initial_volume
            || a.controls.slider_position(volume) != initial_volume
        {
            return Err("Mute changed the remembered native volume position".into());
        }
        capture_frame(&a, &dir.join("render-volume-muted.bmp"))?;
    }
    SendMessageW(mute, BM_CLICK, 0, 0);
    if cell.borrow().muted || cell.borrow().controls.slider_position(volume) != initial_volume {
        return Err("Unmute did not preserve the native volume position".into());
    }
    SendMessageW(volume, TBM_SETPOS, 1, 31);
    SendMessageW(hwnd, WM_HSCROLL, TB_LINEUP as WPARAM, volume as LPARAM);
    if cell.borrow().volume != 31 {
        return Err("Actual native volume slider did not update volume".into());
    }
    {
        let mut a = cell.borrow_mut();
        a.volume = 0;
        a.muted = true;
        a.ingest(files::expand_paths(vec![dir.join("local.m3u")])?, false);
    }
    if !wait_for(
        || {
            let a = cell.borrow();
            a.snapshot.state == 3 && a.snapshot.time > 100
        },
        8,
    ) {
        return Err("Native App did not start playlist audio".into());
    }
    {
        let a = cell.borrow();
        if IsWindowEnabled(a.controls.seek) == 0 {
            return Err("Active native seek control did not enable".into());
        }
        capture_frame(&a, &dir.join("render-audio.bmp"))?;
    }
    click_button(cell, Action::PlayPause)?;
    if !wait_for(|| cell.borrow().snapshot.state == 4, 3) {
        return Err("Native play/pause button did not pause".into());
    }
    let seek = cell.borrow().controls.seek;
    let saved = cell.borrow().snapshot.time;
    SendMessageW(seek, TBM_SETPOS, 1, 2500);
    SendMessageW(hwnd, WM_HSCROLL, TB_THUMBTRACK as WPARAM, seek as LPARAM);
    SendMessageW(seek, TBM_SETPOS, 1, 5000);
    SendMessageW(hwnd, WM_HSCROLL, TB_THUMBTRACK as WPARAM, seek as LPARAM);
    {
        let a = cell.borrow();
        if a.seek_preview.is_none()
            || (a.seek_preview.unwrap() - 2500).abs() > 1000
            || (a.snapshot.time - saved).abs() > 350
        {
            return Err("Seek preview changed actual playback before release".into());
        }
    }
    SendMessageW(hwnd, WM_HSCROLL, TB_ENDTRACK as WPARAM, seek as LPARAM);
    if cell.borrow().seek_preview.is_some() {
        return Err("Seek preview remained after release".into());
    }
    if !wait_for(|| (cell.borrow().snapshot.time - 2500).abs() < 1100, 4) {
        return Err("Native slider did not seek".into());
    }
    click_button(cell, Action::PlayPause)?;
    if !wait_for(|| cell.borrow().snapshot.state == 3, 3) {
        return Err("Native play/pause did not resume".into());
    }
    click_button(cell, Action::Next)?;
    if !wait_for(
        || {
            let a = cell.borrow();
            a.queue.index == Some(1)
                && a.video_visible
                && a.snapshot.state == 3
                && a.snapshot.time > 100
        },
        8,
    ) {
        return Err("Native next button did not open visible video output".into());
    }
    {
        let a = cell.borrow();
        capture_frame(&a, &dir.join("render-video-chrome.bmp"))?;
    }
    click_button(cell, Action::Fullscreen)?;
    if !cell.borrow().fullscreen {
        return Err("Fullscreen control failed".into());
    }
    SendMessageW(hwnd, WM_KEYDOWN, VK_ESCAPE as usize, 0);
    if cell.borrow().fullscreen {
        return Err("Escape did not leave fullscreen".into());
    }
    click_button(cell, Action::Stop)?;
    if cell.borrow().active {
        return Err("Native stop control failed".into());
    }
    {
        let mut a = cell.borrow_mut();
        if a.layout.video.top != 0
            || a.layout.video.left != 0
            || a.layout.video.right != a.layout.client.right
        {
            return Err("The full media canvas must remain unobstructed".into());
        }
        let v = a.layout.video;
        let c = a.layout.client;
        let f = a.layout.footer;
        if v.left != 0
            || v.top != 0
            || v.right != c.right
            || v.bottom != f.top
            || f.bottom != c.bottom
        {
            return Err("Video surface does not fill the client above the footer".into());
        }
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(a.video, &mut r) == 0 {
            return Err("Video child rectangle unavailable".into());
        }
        let mut tl = POINT {
            x: r.left,
            y: r.top,
        };
        let mut br = POINT {
            x: r.right,
            y: r.bottom,
        };
        ScreenToClient(hwnd, &mut tl);
        ScreenToClient(hwnd, &mut br);
        if (tl.x, tl.y, br.x, br.y) != (v.left, v.top, v.right, v.bottom) {
            return Err("Actual child rectangle does not match video-first layout".into());
        }
        let items = a.main_menu_items();
        for id in [10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 1, 2, 3, 4] {
            if !items.iter().any(|item| item.0 == id) {
                return Err(format!("Missing native media menu command {id}"));
            }
        }
        let popup = App::build_popup(&items);
        if popup == 0 {
            return Err("Native menu construction failed".into());
        }
        let count = GetMenuItemCount(popup);
        DestroyMenu(popup);
        if count != items.len() as i32 {
            return Err("Native menu item count mismatch".into());
        }
        let old_repeat = a.repeat;
        a.dispatch_main_menu(2);
        if a.repeat == old_repeat {
            return Err("Native media menu repeat dispatch failed".into());
        }
        a.dispatch_main_menu(2);
        let old_autoplay = a.autoplay;
        a.dispatch_main_menu(1);
        if a.autoplay == old_autoplay {
            return Err("Native media menu autoplay dispatch failed".into());
        }
        a.dispatch_main_menu(1);
        let before_count = a.queue.paths.len();
        a.dispatch_main_menu(17);
        if a.queue.paths.len() + 1 != before_count {
            return Err("Remove-current did not update background playlist".into());
        }
        a.dispatch_main_menu(18);
        if !a.queue.paths.is_empty() || a.active {
            return Err("Clear playlist failed".into());
        }
        if a.layout.video.top != 0
            || a.layout.video.left != 0
            || a.layout.video.right != a.layout.client.right
        {
            return Err("On-demand menu changed the fixed video-first layout".into());
        }
    }
    Ok(vec!["Actual native BUTTON and TRACKBAR classes, IDs, ranges, tab targets and idle/active states verified".into(),"Native BUTTON playback/pause and TRACKBAR volume and seek preview/commit/resume verified".into(),"Next item produced an embedded video surface".into(),"Fullscreen, Escape and stop verified".into(),"Actual child rectangle fills client above slim footer; no queue pane or header".into(),"Native media menu command inventory and repeat/autoplay dispatch verified".into(),"Exact native GDI client frames rendered for inspection".into()])
}
unsafe fn native_audio_checks(hwnd: HWND, dir: &Path) -> Result<Vec<String>, String> {
    let cell = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<App>);
    let mut results = Vec::new();
    for file in ["tagged-silent.mp3", "tagged-silent.flac"] {
        let path = dir.join(file);
        if !path.is_file() {
            continue;
        }
        {
            let mut a = cell.borrow_mut();
            a.volume = 0;
            a.muted = true;
            a.ingest(files::expand_paths(vec![path.clone()])?, false);
        }
        if !wait_for(
            || {
                let a = cell.borrow();
                a.active && a.audio_only && a.snapshot.state == 3 && a.snapshot.time > 80
            },
            8,
        ) {
            return Err(format!(
                "Tagged fixture {file} did not enter audio-only view"
            ));
        }
        {
            let mut a = cell.borrow_mut();
            a.play_pause();
        }
        if !wait_for(
            || {
                let a = cell.borrow();
                a.snapshot.state == 4
                    && a.metadata.title == "Prism Silent Fixture"
                    && a.metadata.artist == "Prism QA Artist"
                    && a.metadata.album == "Prism QA Album"
                    && a.artwork.is_some()
            },
            7,
        ) {
            let a = cell.borrow();
            return Err(format!("Tagged fixture {file} metadata/artwork unavailable: title={},artist={},album={},artwork={},state={}",a.metadata.title,a.metadata.artist,a.metadata.album,a.artwork.is_some(),a.snapshot.state));
        }
        let old_generation;
        {
            let mut a = cell.borrow_mut();
            let art = a.artwork.as_ref().unwrap();
            if art.width != 96 || art.height != 96 || art.pixels.len() != 96 * 96 * 4 {
                return Err(format!("Unexpected decoded cover dimensions for {file}"));
            }
            let presets = a.engine.as_ref().unwrap().equalizer_presets();
            let preset = presets
                .first()
                .ok_or("No LibVLC equalizer presets returned")?
                .clone();
            a.apply_equalizer(Some(preset.0))?;
            if a.equalizer != Some(preset.0) {
                return Err("Equalizer preset selection did not persist".into());
            }
            a.apply_equalizer(None)?;
            if a.equalizer.is_some() {
                return Err("Equalizer Off did not restore original selection".into());
            }
            let capture = if file.ends_with(".mp3") {
                "render-music-tagged.bmp"
            } else {
                "render-music-flac.bmp"
            };
            capture_frame(&a, &dir.join(capture))?;
            old_generation = a.artwork_generation;
            a.ingest(files::expand_paths(vec![dir.join("silent.wav")])?, false);
            if a.artwork.is_some()
                || a.metadata.title == "Prism Silent Fixture"
                || a.artwork_generation == old_generation
            {
                return Err("Old music title or cover survived track switch".into());
            }
            let synthetic = Artwork {
                width: 1,
                height: 1,
                pixels: vec![0, 0, 0, 255],
            };
            if a.accept_artwork(old_generation, Some(synthetic)) || a.artwork.is_some() {
                return Err("Stale artwork result accepted after track switch".into());
            }
            a.stop();
        }
        results.push(format!("Tagged {file}: local title/artist/album, 96x96 cover, equalizer preset+Off, stale-result rejection and native audio render verified"));
    }
    Ok(results)
}
unsafe fn native_lifecycle_checks(hwnd: HWND, dir: &Path) -> Result<Vec<String>, String> {
    let long = dir.join("long-geometric.avi");
    if !dir.join(".prism-advanced-fixtures").is_file() || !long.is_file() {
        return Ok(vec![]);
    }
    let cell = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<App>);
    // Temporarily stop this isolated player's timer to reproduce a native
    // modal dialog holding App while playback advances independently.
    KillTimer(hwnd, TIMER);
    let mut timer_msg: MSG = std::mem::zeroed();
    while PeekMessageW(&mut timer_msg, hwnd, WM_TIMER, WM_TIMER, PM_REMOVE) != 0 {}
    let resume_result = (|| -> Result<(), String> {
        {
            let mut a = cell.borrow_mut();
            a.settings.resume_enabled = true;
            a.settings.clear_resume();
            a.settings.remember(&long, 18000, 36000);
            a.save_preferences();
            a.volume = 0;
            a.muted = true;
            a.ingest(files::expand_paths(vec![long.clone()])?, false);
        }
        if !wait_for(
            || {
                cell.borrow().engine.as_ref().is_some_and(|e| {
                    let s = e.status();
                    s.state == 3 && s.seekable && e.video_outputs() > 0
                })
            },
            8,
        ) {
            return Err("Resume race fixture did not play".into());
        }
        {
            let mut a = cell.borrow_mut();
            if a.resume_checked {
                return Err("Fixture unexpectedly ran the UI timer".into());
            }
            a.stop();
            if Settings::load(a.profile.as_deref()).resume_position(&long, 36000) != Some(18000) {
                return Err("Early stop erased unresolved saved resume".into());
            }
            a.ingest(files::expand_paths(vec![long.clone()])?, false);
        }
        if !wait_for(
            || {
                cell.borrow().engine.as_ref().is_some_and(|e| {
                    let s = e.status();
                    s.state == 3 && s.seekable && e.video_outputs() > 0
                })
            },
            8,
        ) {
            return Err("Second resume fixture did not play".into());
        }
        {
            let mut a = cell.borrow_mut();
            a.resume_checked = true;
            a.engine.as_mut().unwrap().seek(12000);
        }
        if !wait_for(
            || {
                cell.borrow()
                    .engine
                    .as_ref()
                    .is_some_and(|e| (e.status().time - 12000).abs() < 1100)
            },
            4,
        ) {
            return Err("Decoder seek did not settle during blocked timer".into());
        }
        {
            let mut a = cell.borrow_mut();
            if a.snapshot.time > 1000 {
                return Err("UI snapshot was not stale in fixture".into());
            }
            a.save_resume();
            let actual = Settings::load(a.profile.as_deref())
                .resume_position(&long, 36000)
                .ok_or("Fresh decoder position not saved")?;
            if (actual - 12000).abs() > 1500 {
                return Err(format!("Resume used old UI time: {actual}"));
            }
            a.stop();
            a.settings.resume_enabled = false;
            a.settings.clear_resume();
            a.save_preferences();
        }
        Ok(())
    })();
    SetTimer(hwnd, TIMER, 200, None);
    resume_result?;
    // Force the timer to miss B near the end. Native decoder must reach
    // Ended, then the controller must restart this item at A, not autoplay.
    {
        let mut a = cell.borrow_mut();
        a.ingest(files::expand_paths(vec![long.clone()])?, false);
    }
    if !wait_for(
        || {
            let a = cell.borrow();
            a.active
                && a.video_visible
                && a.snapshot.state == 3
                && a.snapshot.seekable
                && a.snapshot.duration > 30_000
        },
        8,
    ) {
        return Err("EOF loop fixture did not play".into());
    }
    {
        let mut a = cell.borrow_mut();
        let d = a.snapshot.duration;
        a.loop_range.mark_a(4000, d).map_err(str::to_owned)?;
        a.loop_range.mark_b(d - 300, d).map_err(str::to_owned)?;
        a.set_ratio(false, Some("4:3"))?;
        a.seek(d - 1000);
    }
    KillTimer(hwnd, TIMER);
    let mut timer_msg: MSG = std::mem::zeroed();
    while PeekMessageW(&mut timer_msg, hwnd, WM_TIMER, WM_TIMER, PM_REMOVE) != 0 {}
    let ended = wait_for(
        || {
            cell.borrow()
                .engine
                .as_ref()
                .is_some_and(|e| e.status().state == 6)
        },
        8,
    );
    if ended {
        cell.borrow_mut().tick();
    }
    SetTimer(hwnd, TIMER, 200, None);
    if !ended {
        return Err("EOF fixture did not reach actual decoder Ended".into());
    }
    if !wait_for(
        || {
            let a = cell.borrow();
            a.active
                && a.snapshot.state == 3
                && a.loop_range.a == Some(4000)
                && a.aspect.as_deref() == Some("4:3")
                && a.current.as_ref() == Some(&long)
                && a.engine.as_ref().is_some_and(|e| {
                    let native = e.status();
                    native.state == 3 && (3000..7000).contains(&native.time)
                })
                && (3000..7000).contains(&a.snapshot.time)
        },
        8,
    ) {
        let a = cell.borrow();
        return Err(format!("Missed A-B boundary: active={},snapshot={:?},native={:?},pending={},range={:?},aspect={:?},audio_delay={},native_audio_delay={:?},video_visible={},queue_index={:?},same_item={},message={}",
            a.active,a.snapshot,a.engine.as_ref().map(|e|e.status()),a.pending_loop_restart.is_some(),a.loop_range,a.aspect,a.track_tuning.audio_delay,a.engine.as_ref().map(|e|e.audio_delay_ms()),a.video_visible,a.queue.index,a.current.as_ref()==Some(&long),a.message));
    }
    {
        let mut a = cell.borrow_mut();
        a.clear_loop();
        a.stop();
    }
    // Exercise audio synchronization on a real audio stream, not the
    // earlier video-only fixture. The WAV contains exclusively zero PCM.
    let silent = dir.join("long-silent.wav");
    if !silent.is_file() {
        return Err("Long synthetic silent-audio fixture is missing".into());
    }
    {
        let mut a = cell.borrow_mut();
        a.ingest(files::expand_paths(vec![silent.clone()])?, false);
    }
    if !wait_for(
        || {
            let a = cell.borrow();
            a.active
                && a.audio_only
                && a.snapshot.state == 3
                && a.snapshot.seekable
                && a.snapshot.duration > 30000
        },
        8,
    ) {
        return Err("Audio loop fixture did not play".into());
    }
    {
        let mut a = cell.borrow_mut();
        let d = a.snapshot.duration;
        a.loop_range.mark_a(4000, d).map_err(str::to_owned)?;
        a.loop_range.mark_b(d - 300, d).map_err(str::to_owned)?;
        a.set_delay(false, 100)?;
        a.seek(d - 1000);
    }
    KillTimer(hwnd, TIMER);
    let mut timer_msg: MSG = std::mem::zeroed();
    while PeekMessageW(&mut timer_msg, hwnd, WM_TIMER, WM_TIMER, PM_REMOVE) != 0 {}
    let audio_ended = wait_for(
        || {
            cell.borrow()
                .engine
                .as_ref()
                .is_some_and(|e| e.status().state == 6)
        },
        8,
    );
    if audio_ended {
        cell.borrow_mut().tick();
    }
    SetTimer(hwnd, TIMER, 200, None);
    if !audio_ended {
        return Err("Audio loop fixture did not reach actual EOF".into());
    }
    if !wait_for(
        || {
            let a = cell.borrow();
            a.active
                && a.audio_only
                && a.current.as_ref() == Some(&silent)
                && a.loop_range.a == Some(4000)
                && a.track_tuning.audio_delay == 100
                && a.engine.as_ref().is_some_and(|e| {
                    let native = e.status();
                    native.state == 3
                        && (3000..7000).contains(&native.time)
                        && e.audio_delay_ms() == 100
                })
        },
        8,
    ) {
        let a = cell.borrow();
        return Err(format!("Audio EOF loop restart failed: snapshot={:?},native={:?},pending={},range={:?},audio_delay={},native_audio_delay={:?},same_item={}",a.snapshot,a.engine.as_ref().map(|e|e.status()),a.pending_loop_restart.is_some(),a.loop_range,a.track_tuning.audio_delay,a.engine.as_ref().map(|e|e.audio_delay_ms()),a.current.as_ref()==Some(&silent)));
    }
    {
        let mut a = cell.borrow_mut();
        a.clear_loop();
        a.stop();
    }
    // A close request dispatched while a native modal loop owns our RefCell
    // must be queued, not destroyed reentrantly and not silently lost. This
    // test retains the isolated app for the remaining regression checks.
    {
        let _borrow = cell.borrow_mut();
        SendMessageW(hwnd, WM_CLOSE, 0, 0);
        let key = wide("PrismClosePending");
        if IsWindow(hwnd) == 0 || GetPropW(hwnd, key.as_ptr()) == 0 {
            return Err("Reentrant native close request was lost".into());
        }
        RemovePropW(hwnd, key.as_ptr());
    }
    Ok(vec![
        "Unresolved resume survived early stop; fresh native decoder position saved while UI timer was blocked".into(),
        "Delayed A-B poll missed B, reached real EOF, and restarted the same local video at A with preserved native aspect; actual silent-audio EOF loop restored A and signed synchronization".into(),
        "Reentrant native close retained until outer App borrow is released".into(),
    ])
}
unsafe fn native_advanced_checks(hwnd: HWND, dir: &Path) -> Result<Vec<String>, String> {
    let long = dir.join("long-geometric.avi");
    if !dir.join(".prism-advanced-fixtures").is_file() || !long.is_file() {
        return Ok(vec![]);
    }
    let cell = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<App>);
    let mut results = Vec::new();
    {
        let mut a = cell.borrow_mut();
        a.settings.resume_enabled = true;
        a.settings.clear_resume();
        a.resume_suppressed = false;
        a.volume = 0;
        a.muted = true;
        let audio = dir.join("long-silent.wav");
        if !audio.is_file() {
            return Err("Advanced synthetic silent audio missing".into());
        }
        a.ingest(files::expand_paths(vec![audio])?, false);
    }
    if !wait_for(
        || {
            let a = cell.borrow();
            a.active && a.audio_only && a.snapshot.state == 3 && a.snapshot.duration > 30_000
        },
        8,
    ) {
        return Err("Long synthetic silent audio did not start".into());
    }
    for target in [100, -100, 0] {
        cell.borrow_mut().set_delay(false, target)?;
        if !wait_for(
            || {
                cell.borrow()
                    .engine
                    .as_ref()
                    .is_some_and(|e| e.audio_delay_ms() == target)
            },
            2,
        ) {
            return Err(format!(
                "Signed audio delay {target}ms did not read back on the actual silent audio input"
            ));
        }
    }
    {
        let mut a = cell.borrow_mut();
        a.ingest(files::expand_paths(vec![long.clone()])?, false);
    }
    if !wait_for(
        || {
            let a = cell.borrow();
            a.active
                && a.video_visible
                && a.snapshot.seekable
                && a.snapshot.state == 3
                && a.snapshot.duration > 30_000
        },
        8,
    ) {
        return Err("Advanced local video failed to play".into());
    }
    {
        let mut a = cell.borrow_mut();
        let size = a
            .engine
            .as_ref()
            .and_then(|e| e.video_size())
            .ok_or("Decoded video dimensions missing")?;
        if size != (96, 54) {
            return Err(format!("Unexpected source dimensions {size:?}"));
        }
        a.set_ratio(false, Some("4:3"))?;
        a.set_ratio(true, Some("16:9"))?;
        a.set_zoom(1.25)?;
        a.set_ratio(false, None)?;
        a.set_ratio(true, None)?;
        a.set_zoom(0.0)?;
        a.engine
            .as_mut()
            .unwrap()
            .add_subtitle(&dir.join("geometric.srt"))?;
    }
    if !wait_for(
        || {
            cell.borrow()
                .engine
                .as_ref()
                .is_some_and(|e| e.subtitle_tracks().iter().any(|(id, _)| *id >= 0))
        },
        4,
    ) {
        return Err("Synthetic SRT did not expose a native subtitle track".into());
    }
    for target in [100, -100, 0] {
        cell.borrow_mut().set_delay(true, target)?;
        if !wait_for(
            || {
                cell.borrow()
                    .engine
                    .as_ref()
                    .is_some_and(|e| e.subtitle_delay_ms() == target)
            },
            2,
        ) {
            return Err(format!(
                "Signed subtitle delay {target}ms did not read back on attached SRT"
            ));
        }
    }
    {
        let mut a = cell.borrow_mut();
        a.engine.as_mut().unwrap().next_frame()?;
        results.push("Native video source dimensions, aspect/crop/zoom requests, signed audio/subtitle delays and frame-step request verified".into());
    }
    if !wait_for(|| cell.borrow().snapshot.state == 4, 3) {
        return Err("Frame-step request did not pause playback".into());
    }
    {
        let mut a = cell.borrow_mut();
        let d = a.snapshot.duration;
        a.loop_range.mark_a(4000, d).map_err(str::to_owned)?;
        a.loop_range.mark_b(6500, d).map_err(str::to_owned)?;
        a.seek(8000);
        a.play_pause();
    }
    if !wait_for(
        || {
            let a = cell.borrow();
            a.snapshot.state == 3 && (3500..6500).contains(&a.snapshot.time)
        },
        6,
    ) {
        return Err("A-B loop did not seek real playback to its start".into());
    }
    {
        let mut a = cell.borrow_mut();
        a.clear_loop();
        a.dispatch_main_menu(30);
        if a.mode != WindowMode::Music
            || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST as isize == 0
            || !a.layout.footer_visible
        {
            return Err("Compact native music mode failed".into());
        }
        if a.layout.client.right >= 760 {
            return Err("Compact mode did not reduce client width".into());
        }
        capture_frame(&a, &dir.join("render-compact.bmp"))?;
        a.dispatch_main_menu(31);
        if a.mode != WindowMode::PictureInPicture
            || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST as isize == 0
        {
            return Err("Picture-in-picture native topmost failed".into());
        }
        capture_frame(&a, &dir.join("render-pip.bmp"))?;
        a.dispatch_main_menu(31);
        if a.mode != WindowMode::Normal {
            return Err("PiP restore failed".into());
        }
        a.dispatch_main_menu(32);
        if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST as isize == 0 {
            return Err("Always-on-top option failed".into());
        }
        a.dispatch_main_menu(32);
        if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST as isize != 0 {
            return Err("Topmost did not restore".into());
        }
        a.fullscreen();
        if !a.fullscreen {
            return Err("Advanced fullscreen enter failed".into());
        }
    }
    if !wait_for(|| cell.borrow().auto_hide.hidden, 5) {
        return Err("Fullscreen video controls did not auto-hide after idle".into());
    }
    {
        let mut a = cell.borrow_mut();
        if a.layout.footer_visible
            || a.layout.video.bottom != a.layout.client.bottom
            || IsWindowVisible(a.controls.seek) != 0
            || IsWindowVisible(a.controls.volume) != 0
        {
            return Err(
                "Hidden fullscreen footer still occupies video or clickable controls".into(),
            );
        }
        for action in [
            Action::Open,
            Action::Prev,
            Action::PlayPause,
            Action::Stop,
            Action::Next,
            Action::Mute,
            Action::Fullscreen,
            Action::Settings,
        ] {
            if a.controls
                .button_hwnd(action)
                .is_some_and(|h| IsWindowVisible(h) != 0)
            {
                return Err("Hidden fullscreen button stays visible".into());
            }
        }
        a.reveal_footer();
        if !a.layout.footer_visible || IsWindowVisible(a.controls.seek) == 0 {
            return Err("Fullscreen footer reveal failed".into());
        }
        a.fullscreen();
        if a.fullscreen {
            return Err("Fullscreen exit failed".into());
        }
        a.play_pause();
        results.push("A-B loop performed real seek; compact/PiP/topmost restored; fullscreen timer hides native controls and expands video, reveal restores them".into());
    }
    if !wait_for(|| cell.borrow().snapshot.state == 4, 3) {
        return Err("Pause before independent thumbnail test failed".into());
    }
    KillTimer(hwnd, TIMER);
    let sampled = (|| -> Result<(u32, u32, [u8; 3], i64), String> {
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut r);
        let point = POINT {
            x: r.left + 120,
            y: r.top + 100,
        };
        let until = Instant::now() + Duration::from_secs(8);
        while Instant::now() < until {
            {
                let mut a = cell.borrow_mut();
                let duration = a.snapshot.duration;
                a.preview
                    .hover(&long, 18000, duration, point, Some((96, 54)));
                a.preview.poll();
                if let Some(sample) = a.preview.qa_frame_sample() {
                    return Ok(sample);
                }
            }
            pump();
            std::thread::sleep(Duration::from_millis(40));
        }
        Err("Independent timeline preview did not decode".into())
    })();
    {
        let mut a = cell.borrow_mut();
        a.preview.hide();
    }
    SetTimer(hwnd, TIMER, 200, None);
    let (w, h, rgb, ms) = sampled?;
    if w == 0 || h == 0 || rgb[0] < 100 || rgb[1] > 130 || rgb[2] < 150 || (ms - 18000).abs() > 2000
    {
        return Err(format!(
            "Unexpected synthetic preview frame {w}x{h} {rgb:?} at {ms}ms"
        ));
    }
    if cell.borrow().preview.is_shown() {
        return Err("Thumbnail popup stayed visible after hide".into());
    }
    results.push(format!("Independent actual timeline thumbnail: {w}x{h}, center RGB {rgb:?}, decoded {ms}ms; popup cleared without changing primary seek"));
    {
        let mut a = cell.borrow_mut();
        a.seek(18000);
    }
    if !wait_for(
        || {
            let a = cell.borrow();
            a.snapshot.state == 4 && (a.snapshot.time - 18000).abs() < 1300
        },
        4,
    ) {
        return Err("Resume fixture seek failed".into());
    }
    {
        let mut a = cell.borrow_mut();
        a.stop();
        let stored = Settings::load(a.profile.as_deref());
        if stored.resume_position(&long, 36000).is_none() {
            return Err("Resume save did not persist".into());
        }
        let audio = dir.join("long-silent.wav");
        if !audio.is_file() {
            return Err("Advanced synthetic silent audio missing".into());
        }
        a.ingest(files::expand_paths(vec![audio])?, false);
    }
    if !wait_for(
        || {
            let a = cell.borrow();
            a.active && a.audio_only && a.snapshot.state == 3 && a.snapshot.duration > 30_000
        },
        8,
    ) {
        return Err("Long synthetic silent audio did not start".into());
    }
    for target in [100, -100, 0] {
        cell.borrow_mut().set_delay(false, target)?;
        if !wait_for(
            || {
                cell.borrow()
                    .engine
                    .as_ref()
                    .is_some_and(|e| e.audio_delay_ms() == target)
            },
            2,
        ) {
            return Err(format!(
                "Signed audio delay {target}ms did not read back on the actual silent audio input"
            ));
        }
    }
    {
        let mut a = cell.borrow_mut();
        a.ingest(files::expand_paths(vec![long.clone()])?, false);
    }
    if !wait_for(
        || {
            let a = cell.borrow();
            a.active
                && a.video_visible
                && a.snapshot.state == 3
                && (a.snapshot.time - 18000).abs() < 2000
        },
        8,
    ) {
        return Err("Reopened video did not resume at previous position".into());
    }
    {
        let mut a = cell.borrow_mut();
        a.dispatch_main_menu(36);
        a.stop();
        if Settings::load(a.profile.as_deref())
            .resume_position(&long, 36000)
            .is_some()
        {
            return Err("Clear resume did not remove the record".into());
        }
        // Store a deterministic fixture-only restart case for independent QA.
        a.settings.resume_enabled = true;
        a.settings.remember(&long, 18000, 36000);
        a.settings.light_theme = true;
        a.settings.accent = theme::rgb(120, 80, 190);
        a.apply_theme();
        capture_frame(&a, &dir.join("render-light-theme.bmp"))?;
        let restored = Settings::load(a.profile.as_deref());
        if !restored.light_theme
            || restored.accent != theme::rgb(120, 80, 190)
            || restored.resume_position(&long, 36000) != Some(18000)
        {
            return Err("Theme/resume QA profile reload failed".into());
        }
    }
    results.push("Video resume stored/restored at 18s, clear tested; isolated QA profile contains intentional 18s resume and Light/custom accent for restart verification".into());
    Ok(results)
}
unsafe fn self_test(hwnd: HWND, video: HWND, dir: &Path) -> Result<String, String> {
    if !dir.join(".prism-synthetic-fixtures").is_file() {
        return Err("Fixture marker missing".into());
    }
    // Off-screen is deliberate: this test is not a user-facing player window.
    SetWindowPos(
        hwnd,
        0,
        -20000,
        -20000,
        900,
        600,
        SWP_NOZORDER | SWP_NOACTIVATE,
    );
    ShowWindow(hwnd, SW_SHOWNA);
    video_surface::resize(
        video,
        RECT {
            left: 0,
            top: 0,
            right: 640,
            bottom: 360,
        },
    );
    video_surface::set_visible(video, true);
    let mut e = Engine::new(video)?;
    let mut results = vec![format!("Engine initialized ({})", e.version())];
    e.open(&dir.join("silent.wav"))?;
    e.set_volume(0);
    e.set_mute(true);
    if !wait_for(
        || {
            let s = e.status();
            s.state == 3 && s.duration > 4000 && s.time > 100
        },
        8,
    ) {
        return Err(format!(
            "Silent WAV did not advance: state {}",
            e.status().state
        ));
    }
    results.push(format!(
        "WAV playback duration={}ms time={}ms",
        e.status().duration,
        e.status().time
    ));
    e.toggle_pause();
    if !wait_for(|| e.status().state == 4, 3) {
        return Err("Pause failed".into());
    }
    results.push("Pause verified".into());
    e.seek(2200);
    if !wait_for(|| (e.status().time - 2200).abs() < 900, 3) {
        return Err("Seek failed".into());
    }
    results.push("Seek verified".into());
    e.toggle_pause();
    if !wait_for(|| e.status().state == 3, 3) {
        return Err("Resume failed".into());
    }
    e.stop();
    results.push("Resume and stop verified".into());
    e.open(&dir.join("geometric.avi"))?;
    e.set_volume(0);
    e.set_mute(true);
    if !wait_for(
        || {
            let s = e.status();
            s.state == 3 && s.time > 100 && e.video_outputs() > 0
        },
        8,
    ) {
        return Err(format!(
            "AVI video output did not advance: state {} vout {}",
            e.status().state,
            e.video_outputs()
        ));
    }
    results.push(format!(
        "AVI native video output verified ({} output)",
        e.video_outputs()
    ));
    e.stop();
    // These optional fixtures are generated from the silent WAV and geometric AVI only.
    for (fixture, video_expected) in [
        ("synthetic.mp4", true),
        ("synthetic.flac", false),
        ("synthetic.ogg", false),
        ("silent-aac.m4a", false),
    ] {
        let path = dir.join(fixture);
        if !path.is_file() {
            continue;
        }
        e.open(&path)?;
        e.set_volume(0);
        e.set_mute(true);
        if !wait_for(
            || {
                let s = e.status();
                s.state == 3 && s.time > 100 && (!video_expected || e.video_outputs() > 0)
            },
            8,
        ) {
            return Err(format!(
                "Synthetic format {fixture} did not play: state {}",
                e.status().state
            ));
        }
        results.push(format!("Synthetic {fixture}: actual playback verified"));
        e.stop();
    }
    drop(e);
    let p = files::expand_paths(vec![dir.join("local.m3u")])?;
    if p.len() < 2 {
        return Err("Local playlist did not expand".into());
    }
    results.push(format!("Local playlist expanded {} entries", p.len()));
    results.extend(native_app_checks(hwnd, dir)?);
    results.extend(native_audio_checks(hwnd, dir)?);
    results.extend(native_lifecycle_checks(hwnd, dir)?);
    results.extend(native_advanced_checks(hwnd, dir)?);
    Ok(format!("PASS\n{}\n", results.join("\n")))
}
unsafe fn route_native_shortcut(hwnd: HWND, m: &MSG) -> bool {
    if !matches!(m.message, WM_KEYDOWN | WM_SYSKEYDOWN) || m.hwnd == hwnd {
        return false;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<App>;
    if ptr.is_null() {
        return false;
    }
    let native = (*ptr)
        .try_borrow()
        .is_ok_and(|a| a.is_native_control(m.hwnd));
    if !native {
        return false;
    }
    let key = m.wParam as u32;
    let control = GetKeyState(VK_CONTROL as i32) < 0;
    let shift = GetKeyState(VK_SHIFT as i32) < 0;
    let alt = GetKeyState(VK_MENU as i32) < 0;
    let explicit_remap = (*ptr)
        .try_borrow()
        .is_ok_and(|a| a.settings.shortcuts.overrides_native_key(key));
    let native_input = !explicit_remap
        && !control
        && !shift
        && !alt
        && [
            VK_SPACE as u32,
            VK_LEFT as u32,
            VK_RIGHT as u32,
            VK_UP as u32,
            VK_DOWN as u32,
        ]
        .contains(&key);
    let custom = (*ptr).try_borrow().is_ok_and(|a| {
        a.settings
            .shortcuts
            .resolve(key, control, shift, alt)
            .is_some()
    });
    let global = key == VK_TAB as u32
        || key == VK_ESCAPE as u32
        || key == VK_APPS as u32
        || (shift && key == VK_F10 as u32)
        || (!native_input && custom);
    if global {
        SendMessageW(hwnd, m.message, m.wParam, m.lParam);
        true
    } else {
        false
    }
}
unsafe fn process_deferred_close(hwnd: HWND) {
    if IsWindow(hwnd) == 0 {
        return;
    }
    let key = wide("PrismClosePending");
    if GetPropW(hwnd, key.as_ptr()) == 0 {
        return;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<App>;
    if !ptr.is_null() && (*ptr).try_borrow().is_ok() {
        RemovePropW(hwnd, key.as_ptr());
        SendMessageW(hwnd, WM_CLOSE, 0, 0);
    }
}
fn main() {
    unsafe {
        let args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
        let test = args.first().is_some_and(|p| p.as_os_str() == "--self-test") && args.len() == 2;
        if test && !args[1].join(".prism-synthetic-fixtures").is_file() {
            std::process::exit(1);
        }
        let profile = if test {
            Some(args[1].join("qa-profile"))
        } else {
            std::env::var_os("PRISM_QA_PROFILE").map(PathBuf::from)
        };
        let settings = Settings::load(profile.as_deref());
        let (hwnd, video) = match create(settings, profile) {
            Ok(v) => v,
            Err(e) => {
                MessageBoxW(
                    0,
                    wide(&e).as_ptr(),
                    wide(NAME).as_ptr(),
                    MB_OK | MB_ICONERROR,
                );
                return;
            }
        };
        if test {
            let dir = &args[1];
            let result = self_test(hwnd, video, dir);
            if dir.join(".prism-synthetic-fixtures").is_file() {
                let report = match &result {
                    Ok(s) => s.clone(),
                    Err(e) => format!("FAIL: {e}\n"),
                };
                let _ = std::fs::write(dir.join("self-test.txt"), report);
            }
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<App>;
            if !ptr.is_null() {
                let mut a = (*ptr).borrow_mut();
                a.stop();
                a.preview.shutdown();
                a.engine.take();
            }
            DestroyWindow(hwnd);
            std::process::exit(if result.is_ok() { 0 } else { 1 });
        }
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<App>;
        {
            let mut a = (*ptr).borrow_mut();
            a.resize();
            if !args.is_empty() {
                match files::expand_paths(args) {
                    Ok(p) => a.ingest(p, false),
                    Err(e) => {
                        a.message = e;
                        a.redraw()
                    }
                }
            }
        }
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, 0, 0, 0) > 0 {
            if !route_native_shortcut(hwnd, &m) {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            process_deferred_close(hwnd);
        }
    }
}

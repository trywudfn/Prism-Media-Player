//! Native Win32 buttons and common-control trackbars. All pointer, keyboard,
//! focus, accessibility, and command semantics are provided by the real controls;
//! only the paint notifications are customized for the player's dark graphite bar.
use crate::{
    theme::{self, Palette},
    ui::{Action, Layout},
};
use std::ptr::null;
use windows_sys::Win32::{
    Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::*,
        Input::KeyboardAndMouse::{
            EnableWindow, GetCapture, GetFocus, IsWindowEnabled, ReleaseCapture, SetFocus,
        },
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

pub const SEEK_ID: u32 = 201;
pub const VOLUME_ID: u32 = 202;
const GET_POS: u32 = WM_USER;
const SEEK_MAX: i32 = 10_000;
const VOLUME_MAX: i32 = 100;
const IDS: [u32; 8] = [101, 102, 103, 104, 105, 106, 107, 108];
const ACTIONS: [Action; 8] = [
    Action::Open,
    Action::Prev,
    Action::PlayPause,
    Action::Stop,
    Action::Next,
    Action::Mute,
    Action::Fullscreen,
    Action::Settings,
];
const NAMES: [&str; 8] = [
    "Open",
    "Previous",
    "Play",
    "Stop",
    "Next",
    "Mute",
    "Fullscreen",
    "Settings",
];
const TIP_LABELS: [&str; 10] = [
    "Open media (Ctrl+O)",
    "Previous item (P)",
    "Play / pause (Space)",
    "Stop (S)",
    "Next item (N)",
    "Mute / unmute (M)",
    "Fullscreen / restore (F11)",
    "Media and settings menu",
    "Seek through the current media",
    "Volume (Up / Down)",
];
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
const fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}
fn width(r: RECT) -> i32 {
    (r.right - r.left).max(0)
}
fn height(r: RECT) -> i32 {
    (r.bottom - r.top).max(0)
}
fn offset(r: RECT, x: i32, y: i32) -> RECT {
    rect(r.left + x, r.top + y, r.right + x, r.bottom + y)
}
fn inset(r: RECT, n: i32) -> RECT {
    rect(r.left + n, r.top + n, r.right - n, r.bottom - n)
}
pub struct Controls {
    parent: HWND,
    buttons: [HWND; 8],
    pub seek: HWND,
    pub volume: HWND,
    tooltip: HWND,
    // TTTOOLINFOW text pointers remain valid for the full tooltip lifetime.
    _tip_texts: Vec<Box<[u16]>>,
}
impl Controls {
    pub fn new(parent: HWND) -> Result<Self, String> {
        unsafe {
            if parent == 0 || IsWindow(parent) == 0 {
                return Err("No native player window.".into());
            }
            let classes = INITCOMMONCONTROLSEX {
                dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_BAR_CLASSES,
            };
            if InitCommonControlsEx(&classes) == 0 {
                return Err("Could not initialize Windows media controls.".into());
            }
            let instance = GetModuleHandleW(null());
            let mut c = Self {
                parent,
                buttons: [0; 8],
                seek: 0,
                volume: 0,
                tooltip: 0,
                _tip_texts: Vec::new(),
            };
            // Create in visual/tab order. Seek comes first (the upper row).
            c.seek = create_slider(parent, instance, SEEK_ID, "Seek", SEEK_MAX, 50, 500)?;
            for i in 0..8 {
                // Volume follows the mute button in tab order.
                if i == 6 {
                    c.volume =
                        create_slider(parent, instance, VOLUME_ID, "Volume", VOLUME_MAX, 1, 5)?;
                }
                let h = CreateWindowExW(
                    0,
                    wide("BUTTON").as_ptr(),
                    wide(NAMES[i]).as_ptr(),
                    WS_CHILD | WS_TABSTOP | WS_CLIPSIBLINGS | BS_OWNERDRAW as u32,
                    0,
                    0,
                    1,
                    1,
                    parent,
                    IDS[i] as isize,
                    instance,
                    null(),
                );
                if h == 0 {
                    return Err(format!("Could not create {} button.", NAMES[i]));
                }
                c.buttons[i] = h;
                SendMessageW(h, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT) as usize, 0);
            }
            c.init_tooltips(instance);
            c.sync(
                false, false, false, false, false, 0, 0, 75, false, false, false,
            );
            Ok(c)
        }
    }
    unsafe fn init_tooltips(&mut self, instance: HINSTANCE) {
        let t = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            TOOLTIPS_CLASSW,
            null(),
            WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            self.parent,
            0,
            instance,
            null(),
        );
        if t == 0 {
            return;
        }
        self.tooltip = t;
        self._tip_texts = TIP_LABELS
            .iter()
            .map(|s| wide(s).into_boxed_slice())
            .collect();
        SendMessageW(t, TTM_SETMAXTIPWIDTH, 0, 280);
        let mut handles = Vec::from(self.buttons);
        handles.extend([self.seek, self.volume]);
        for (i, h) in handles.into_iter().enumerate() {
            let mut tool: TTTOOLINFOW = std::mem::zeroed();
            tool.cbSize = std::mem::size_of::<TTTOOLINFOW>() as u32;
            tool.uFlags = TTF_IDISHWND | TTF_SUBCLASS;
            tool.hwnd = self.parent;
            tool.uId = h as usize;
            tool.lpszText = self._tip_texts[i].as_mut_ptr();
            SendMessageW(t, TTM_ADDTOOLW, 0, (&tool as *const TTTOOLINFOW) as isize);
        }
    }
    pub fn resize(&self, l: &Layout) {
        let rects = [
            l.open,
            l.prev,
            l.play_pause,
            l.stop,
            l.next,
            l.mute,
            l.fullscreen,
            l.settings,
        ];
        unsafe {
            if !l.footer_visible {
                let focus = GetFocus();
                let capture = GetCapture();
                let ours =
                    |h| h != 0 && (self.buttons.contains(&h) || self.seek == h || self.volume == h);
                if ours(capture) {
                    SendMessageW(capture, WM_CANCELMODE, 0, 0);
                    if GetCapture() == capture {
                        ReleaseCapture();
                    }
                }
                if ours(focus) {
                    SetFocus(self.parent);
                }
                if self.tooltip != 0 {
                    SendMessageW(self.tooltip, TTM_POP, 0, 0);
                }
            }
            place(self.seek, l.seek);
            place(self.volume, l.volume);
            for (h, r) in self.buttons.into_iter().zip(rects) {
                place(h, r);
            }
        }
    }
    /// Invalidate the actual HWNDs when the owner changes the data-only theme.
    pub fn redraw_theme(&self) {
        unsafe {
            for h in self.buttons.into_iter().chain([self.seek, self.volume]) {
                if h != 0 {
                    InvalidateRect(h, null(), 0);
                }
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn sync(
        &self,
        playing: bool,
        muted: bool,
        fullscreen: bool,
        active: bool,
        seekable: bool,
        time: i64,
        duration: i64,
        volume: i32,
        seeking: bool,
        can_prev: bool,
        can_next: bool,
    ) {
        unsafe {
            set_name(self.buttons[2], if playing { "Pause" } else { "Play" });
            set_name(self.buttons[5], if muted { "Unmute" } else { "Mute" });
            set_name(
                self.buttons[6],
                if fullscreen {
                    "Exit fullscreen"
                } else {
                    "Fullscreen"
                },
            );
            set_enabled(self.buttons[1], can_prev);
            set_enabled(self.buttons[3], active);
            set_enabled(self.buttons[4], can_next);
            let can_seek = active && seekable && duration > 0;
            set_enabled(self.seek, can_seek);
            if !seeking {
                let p = if can_seek {
                    scaled_position(time, duration)
                } else {
                    0
                };
                set_pos(self.seek, p);
            }
            set_pos(self.volume, volume.clamp(0, VOLUME_MAX));
        }
    }
    pub fn button_action(id: u32) -> Option<Action> {
        IDS.iter().position(|v| *v == id).map(|i| ACTIONS[i])
    }
    pub fn slider_action(&self, hwnd: HWND) -> Option<Action> {
        if hwnd != 0 && hwnd == self.seek {
            Some(Action::Seek)
        } else if hwnd != 0 && hwnd == self.volume {
            Some(Action::Volume)
        } else {
            None
        }
    }
    pub fn slider_position(&self, hwnd: HWND) -> i32 {
        let max = match self.slider_action(hwnd) {
            Some(Action::Seek) => SEEK_MAX,
            Some(Action::Volume) => VOLUME_MAX,
            _ => return 0,
        };
        unsafe { (SendMessageW(hwnd, GET_POS, 0, 0) as i32).clamp(0, max) }
    }
    pub fn seek_ms(&self, duration: i64) -> i64 {
        if duration <= 0 {
            return 0;
        }
        ((self.slider_position(self.seek) as i128 * duration as i128) / SEEK_MAX as i128) as i64
    }
    pub fn button_hwnd(&self, action: Action) -> Option<HWND> {
        ACTIONS
            .iter()
            .position(|v| *v == action)
            .map(|i| self.buttons[i])
            .filter(|h| *h != 0)
    }
    /// Synchronous WM_DRAWITEM can occur while App is mutably borrowed. The
    /// child HWND holds its real accessible state, so draw without borrowing App.
    pub unsafe fn draw_item_unbound(item: &DRAWITEMSTRUCT) -> bool {
        if !is_native_button(item) {
            return false;
        }
        let mut title = [0u16; 32];
        GetWindowTextW(item.hwndItem, title.as_mut_ptr(), title.len() as i32);
        let pause = title[0..5] == [80, 97, 117, 115, 101]; // "Pause"
        let unmute = title[0] == 85; // "Unmute"
        let exit = title[0] == 69; // "Exit fullscreen"
        draw_button(item, pause, unmute, exit);
        true
    }
    /// The actual child trackbars now own WM_PAINT/WM_PRINTCLIENT. Retain the
    /// parent's notification entry point without a second custom-draw renderer.
    pub unsafe fn notify_unbound(_nmhdr: *const NMHDR) -> Option<LRESULT> {
        None
    }
    /// Off-screen preview/QA uses the same paint functions and the controls'
    /// actual text, state and thumb/channel rectangles. It is not a second UI.
    /// On-screen rendering is exclusively native child-window notifications.
    #[cfg(test)]
    pub unsafe fn paint_preview(&self, dc: HDC, l: &Layout) {
        let rects = [
            l.open,
            l.prev,
            l.play_pause,
            l.stop,
            l.next,
            l.mute,
            l.fullscreen,
            l.settings,
        ];
        for (i, r) in rects.into_iter().enumerate() {
            let h = self.buttons[i];
            if h == 0 || width(r) == 0 || height(r) == 0 {
                continue;
            }
            let state = SendMessageW(h, BM_GETSTATE, 0, 0) as u32;
            let mut item: DRAWITEMSTRUCT = std::mem::zeroed();
            item.CtlType = ODT_BUTTON;
            item.CtlID = IDS[i];
            item.hwndItem = h;
            item.hDC = dc;
            item.rcItem = r;
            item.itemState = if IsWindowEnabled(h) == 0 {
                ODS_DISABLED
            } else {
                0
            };
            if state & BST_PUSHED != 0 {
                item.itemState |= ODS_SELECTED
            }
            if state & BST_FOCUS != 0 {
                item.itemState |= ODS_FOCUS
            }
            Self::draw_item_unbound(&item);
        }
        draw_trackbar(dc, self.seek, l.seek);
        draw_trackbar(dc, self.volume, l.volume);
    }
}
impl Drop for Controls {
    fn drop(&mut self) {
        unsafe {
            // The parent normally destroys its children. Clean up the valid
            // handles here as well (including partially constructed controls).
            if self.tooltip != 0
                && IsWindow(self.tooltip) != 0
                && GetWindow(self.tooltip, GW_OWNER) == self.parent
            {
                DestroyWindow(self.tooltip);
            }
            for h in self.buttons.into_iter().chain([self.seek, self.volume]) {
                if h != 0 && IsWindow(h) != 0 && GetParent(h) == self.parent {
                    DestroyWindow(h);
                }
            }
        }
    }
}
unsafe fn create_slider(
    parent: HWND,
    instance: HINSTANCE,
    id: u32,
    name: &str,
    max: i32,
    line: i32,
    page: i32,
) -> Result<HWND, String> {
    let h = CreateWindowExW(
        0,
        TRACKBAR_CLASSW,
        wide(name).as_ptr(),
        WS_CHILD | WS_TABSTOP | WS_CLIPSIBLINGS | TBS_HORZ | TBS_NOTICKS,
        0,
        0,
        1,
        1,
        parent,
        id as isize,
        instance,
        null(),
    );
    if h == 0 {
        return Err(format!("Could not create {name} slider."));
    }
    SendMessageW(h, TBM_SETRANGEMIN, 0, 0);
    SendMessageW(h, TBM_SETRANGEMAX, 0, max as isize);
    SendMessageW(h, TBM_SETLINESIZE, 0, line as isize);
    SendMessageW(h, TBM_SETPAGESIZE, 0, page as isize);
    if SetWindowSubclass(h, Some(trackbar_damage_proc), TRACKBAR_DAMAGE_SUBCLASS, 0) == 0 {
        DestroyWindow(h);
        return Err(format!("Could not install {name} slider repaint handling."));
    }
    Ok(h)
}

// Native trackbars know how to move/invalidate their stock thumb, not the
// custom continuous accent fill. Keep native input and accessibility, but
// invalidate the whole tiny child whenever its actual position changes.
const TRACKBAR_DAMAGE_SUBCLASS: usize = 0x5052_5442;
unsafe extern "system" fn trackbar_damage_proc(
    h: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        RemoveWindowSubclass(h, Some(trackbar_damage_proc), id);
        return DefSubclassProc(h, msg, wp, lp);
    }
    // The real native control retains geometry, focus, range, hover, keyboard
    // and capture semantics; only its paint is owned here. PrintWindow may
    // dispatch either WM_PRINT or WM_PRINTCLIENT, both use the same renderer.
    if msg == WM_PAINT {
        if wp != 0 {
            paint_trackbar_client(h, wp as HDC);
        } else {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            paint_trackbar_client(h, dc);
            EndPaint(h, &ps);
        }
        return 0;
    }
    if msg == WM_PRINTCLIENT || (msg == WM_PRINT && (lp == 0 || (lp as i32 & PRF_CLIENT) != 0)) {
        paint_trackbar_client(h, wp as HDC);
        return 0;
    }
    if msg == WM_ERASEBKGND {
        return 1; // Complete parent-matte backing is filled by draw_trackbar.
    }
    if msg == TBM_SETPOS && wp != 0 {
        // Native redraw=true also updates actual thumb geometry. Suppressing
        // it left the native thumb rectangle stale until a later WM_SIZE.
        // Our authoritative WM_PAINT handles any synchronous native paint;
        // invalidate the entire continuous rail after the native update.
        InvalidateRect(h, null(), 0);
        let result = DefSubclassProc(h, msg, wp, lp);
        InvalidateRect(h, null(), 0);
        return result;
    }
    // A native user drag, channel page-repeat, wheel or keyboard move can
    // change the thumb internally, without sending TBM_SETPOS to the child.
    let may_move = matches!(
        msg,
        WM_LBUTTONDOWN
            | WM_LBUTTONDBLCLK
            | WM_LBUTTONUP
            | WM_KEYDOWN
            | WM_KEYUP
            | WM_MOUSEWHEEL
            | WM_TIMER
            | TBM_SETPOSNOTIFY
    ) || (msg == WM_MOUSEMOVE && GetCapture() == h);
    let before = if may_move {
        Some(SendMessageW(h, GET_POS, 0, 0))
    } else {
        None
    };
    let result = DefSubclassProc(h, msg, wp, lp);
    if IsWindow(h) != 0
        && (before.is_some_and(|p| SendMessageW(h, GET_POS, 0, 0) != p)
            || matches!(msg, WM_SETFOCUS | WM_KILLFOCUS | WM_ENABLE | WM_SIZE))
    {
        InvalidateRect(h, null(), 0);
    }
    result
}
unsafe fn place(h: HWND, r: RECT) {
    if h == 0 {
        return;
    }
    let w = width(r);
    let ht = height(r);
    let flag = if w > 0 && ht > 0 {
        SWP_SHOWWINDOW
    } else {
        SWP_HIDEWINDOW
    };
    SetWindowPos(
        h,
        0,
        r.left,
        r.top,
        w.max(1),
        ht.max(1),
        SWP_NOZORDER | SWP_NOACTIVATE | flag,
    );
}
unsafe fn set_enabled(h: HWND, want: bool) {
    if h != 0 && (IsWindowEnabled(h) != 0) != want {
        // Win32 can drop keyboard focus to NULL when the focused child is
        // disabled (e.g. playback stops while Seek is focused). Hand it to
        // the enabled player first, preserving keyboard shortcuts without
        // stealing focus from a different control or an active modal dialog.
        if !want && GetFocus() == h {
            let parent = GetParent(h);
            if parent != 0 && IsWindowEnabled(parent) != 0 {
                SetFocus(parent);
            }
        }
        EnableWindow(h, want as i32);
        InvalidateRect(h, null(), 0);
    }
}
unsafe fn set_name(h: HWND, title: &str) {
    if h == 0 {
        return;
    }
    let mut existing = [0u16; 32];
    let n = GetWindowTextW(h, existing.as_mut_ptr(), existing.len() as i32);
    let text = wide(title);
    if n < 0 || existing[..(n.max(0) as usize)] != text[..text.len() - 1] {
        SetWindowTextW(h, text.as_ptr());
        InvalidateRect(h, null(), 0);
    }
}
unsafe fn set_pos(h: HWND, pos: i32) {
    if h != 0 && SendMessageW(h, GET_POS, 0, 0) as i32 != pos {
        // Redraw=true is required to update native thumb geometry immediately.
        // The child's subclass replaces actual paint and schedules full damage.
        SendMessageW(h, TBM_SETPOS, 1, pos as isize);
    }
}
fn scaled_position(time: i64, duration: i64) -> i32 {
    if duration <= 0 {
        return 0;
    }
    ((time.clamp(0, duration) as i128 * SEEK_MAX as i128) / duration as i128) as i32
}
unsafe fn native_class(h: HWND, class: &str) -> bool {
    if h == 0 {
        return false;
    }
    let mut text = [0u16; 32];
    let n = GetClassNameW(h, text.as_mut_ptr(), text.len() as i32);
    n > 0
        && n as usize == class.len()
        && text[..n as usize]
            .iter()
            .zip(class.bytes())
            .all(|(a, b)| *a <= 127 && (*a as u8).eq_ignore_ascii_case(&b))
}
unsafe fn is_native_button(item: &DRAWITEMSTRUCT) -> bool {
    item.CtlType == ODT_BUTTON
        && Controls::button_action(item.CtlID).is_some()
        && GetDlgCtrlID(item.hwndItem) == item.CtlID as i32
        && native_class(item.hwndItem, "Button")
}
unsafe fn fill(dc: HDC, r: RECT, c: COLORREF) {
    if dc == 0 || width(r) == 0 || height(r) == 0 {
        return;
    }
    let br = CreateSolidBrush(c);
    if br != 0 {
        FillRect(dc, &r, br);
        DeleteObject(br);
    }
}
unsafe fn line(dc: HDC, p: &[(i32, i32)], c: COLORREF, thick: i32) {
    if p.len() < 2 || p.len() > 12 {
        return;
    }
    let mut points = [POINT { x: 0, y: 0 }; 12];
    for (dst, (x, y)) in points.iter_mut().zip(p.iter()) {
        *dst = POINT { x: *x, y: *y };
    }
    let pen = CreatePen(PS_SOLID, thick, c);
    if pen != 0 {
        let old = SelectObject(dc, pen);
        Polyline(dc, points.as_ptr(), p.len() as i32);
        SelectObject(dc, old);
        DeleteObject(pen);
    }
}
unsafe fn outline(dc: HDC, r: RECT, c: COLORREF) {
    if width(r) > 1 && height(r) > 1 {
        line(
            dc,
            &[
                (r.left, r.top),
                (r.right - 1, r.top),
                (r.right - 1, r.bottom - 1),
                (r.left, r.bottom - 1),
                (r.left, r.top),
            ],
            c,
            1,
        );
    }
}
// Small analytic glyphs, composited against the control's own background.
// <=16x16 pixels, 64 samples/pixel, 1KiB stack; no external bitmap resources.
unsafe fn aa_square(
    dc: HDC,
    x: i32,
    y: i32,
    size: usize,
    foreground: COLORREF,
    background: impl Fn(i32, i32) -> COLORREF,
    inside: impl Fn(f32, f32) -> bool,
) {
    if size == 0 || size > 16 {
        return;
    }
    let mut bits = [0u32; 16 * 16];
    for py in 0..size {
        for px in 0..size {
            let mut covered = 0u32;
            for sy in 0..8 {
                for sx in 0..8 {
                    if inside(
                        px as f32 + (sx as f32 + 0.5) / 8.0,
                        py as f32 + (sy as f32 + 0.5) / 8.0,
                    ) {
                        covered += 1;
                    }
                }
            }
            let bg = background(x + px as i32, y + py as i32);
            let blend = |shift: u32| {
                (((foreground >> shift) & 255) * covered
                    + ((bg >> shift) & 255) * (64 - covered)
                    + 32)
                    / 64
            };
            // 32bpp BI_RGB DIB is BGRA, not COLORREF's RGB byte order.
            bits[py * size + px] = blend(16) | (blend(8) << 8) | (blend(0) << 16);
        }
    }
    let mut info: BITMAPINFO = std::mem::zeroed();
    info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = size as i32;
    info.bmiHeader.biHeight = -(size as i32);
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    StretchDIBits(
        dc,
        x,
        y,
        size as i32,
        size as i32,
        0,
        0,
        size as i32,
        size as i32,
        bits.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}
fn segment_distance2(x: f32, y: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let t = (((x - a.0) * vx + (y - a.1) * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
    (x - a.0 - t * vx).powi(2) + (y - a.1 - t * vy).powi(2)
}
unsafe fn draw_speaker(dc: HDC, x: i32, y: i32, c: COLORREF, bg: COLORREF, muted: bool) {
    aa_square(
        dc,
        x - 8,
        y - 8,
        16,
        c,
        |_, _| bg,
        |px, py| {
            // Filled loudspeaker body and tapered cone, centered on 16px.
            if (1.4..=4.5).contains(&px) && (5.0..=11.0).contains(&py) {
                return true;
            }
            if (4.5..=8.5).contains(&px) {
                let flare = 3.0 + (px - 4.5) * 0.65;
                if (py - 8.0).abs() <= flare {
                    return true;
                }
            }
            if muted {
                return segment_distance2(px, py, (10.6, 5.9), (14.5, 10.1)) <= 0.53
                    || segment_distance2(px, py, (14.5, 5.9), (10.6, 10.1)) <= 0.53;
            }
            let dx = px - 8.2;
            let dy = py - 8.0;
            let r2 = dx * dx + dy * dy;
            // Two concentric arcs with soft coverage edges.
            dx >= 1.35
                && dx >= dy.abs() * 0.76
                && ((3.15f32.powi(2)..=4.45f32.powi(2)).contains(&r2)
                    || (5.75f32.powi(2)..=7.05f32.powi(2)).contains(&r2))
        },
    );
}
// Original small analytic shapes, antialiased by the same bounded sampler
// for every real native button, rather than a mixture of jagged GDI glyphs.
fn inside_rect(x: f32, y: f32, l: f32, t: f32, r: f32, b: f32) -> bool {
    x >= l && x <= r && y >= t && y <= b
}
fn inside_triangle(x: f32, y: f32, a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let side = |p: (f32, f32), q: (f32, f32)| (q.0 - p.0) * (y - p.1) - (q.1 - p.1) * (x - p.0);
    let s0 = side(a, b);
    let s1 = side(b, c);
    let s2 = side(c, a);
    (s0 >= 0.0 && s1 >= 0.0 && s2 >= 0.0) || (s0 <= 0.0 && s1 <= 0.0 && s2 <= 0.0)
}
fn chain(px: f32, py: f32, points: &[(f32, f32)], r: f32) -> bool {
    points
        .windows(2)
        .any(|p| segment_distance2(px, py, p[0], p[1]) <= r * r)
}
unsafe fn draw_action_glyph(
    dc: HDC,
    x: i32,
    y: i32,
    action: Action,
    playing: bool,
    muted: bool,
    fullscreen: bool,
    c: COLORREF,
    bg: COLORREF,
) {
    if action == Action::Mute {
        draw_speaker(dc, x, y, c, bg, muted);
        return;
    }
    aa_square(
        dc,
        x - 8,
        y - 8,
        16,
        c,
        |_, _| bg,
        |px, py| match action {
            Action::Open => {
                chain(
                    px,
                    py,
                    &[
                        (1.2, 12.7),
                        (1.2, 3.0),
                        (5.4, 3.0),
                        (7.2, 4.7),
                        (13.0, 4.7),
                        (13.0, 6.1),
                    ],
                    0.66,
                ) || chain(
                    px,
                    py,
                    &[
                        (1.2, 12.7),
                        (3.8, 6.8),
                        (14.6, 6.8),
                        (12.3, 12.7),
                        (1.2, 12.7),
                    ],
                    0.66,
                )
            }
            Action::Prev => {
                inside_rect(px, py, 1.3, 2.1, 3.4, 13.9)
                    || inside_triangle(px, py, (14.0, 1.7), (4.1, 8.0), (14.0, 14.3))
            }
            Action::PlayPause if playing => {
                inside_rect(px, py, 3.2, 1.6, 6.2, 14.4)
                    || inside_rect(px, py, 9.8, 1.6, 12.8, 14.4)
            }
            Action::PlayPause => inside_triangle(px, py, (3.0, 1.2), (14.6, 8.0), (3.0, 14.8)),
            Action::Stop => inside_rect(px, py, 2.4, 2.4, 13.6, 13.6),
            Action::Next => {
                inside_triangle(px, py, (2.0, 1.7), (11.9, 8.0), (2.0, 14.3))
                    || inside_rect(px, py, 12.6, 2.1, 14.7, 13.9)
            }
            Action::Fullscreen => [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
                .iter()
                .any(|&(sx, sy)| {
                    let p = |dx: f32, dy: f32| (8.0 + sx * dx, 8.0 + sy * dy);
                    if fullscreen {
                        chain(px, py, &[p(6.6, 2.0), p(2.0, 2.0), p(2.0, 6.6)], 0.66)
                    } else {
                        chain(px, py, &[p(6.6, 2.0), p(6.6, 6.6), p(2.0, 6.6)], 0.66)
                    }
                }),
            Action::Settings => [2.8f32, 8.0, 13.2]
                .iter()
                .any(|xx| (px - *xx).powi(2) + (py - 8.0).powi(2) <= 1.32f32.powi(2)),
            _ => false,
        },
    );
}
unsafe fn draw_slim_trackbar(
    dc: HDC,
    h: HWND,
    r: RECT,
    left: i32,
    right: i32,
    cx: i32,
    y: i32,
    enabled: bool,
    p: &Palette,
) {
    // Native thumb and channel positions own interaction; paint one matching
    // 3px rail and 9px antialiased thumb for both seek and volume.
    if right > left {
        fill(dc, rect(left, y - 1, right, y + 2), p.channel);
        if enabled {
            fill(dc, rect(left, y - 1, cx, y + 2), p.accent);
            if p.rail_needs_edge && cx > left {
                fill(dc, rect(left, y - 1, cx, y), p.emphasis);
            }
        }
    }
    let thumb_color = if enabled { p.thumb } else { p.thumb_disabled };
    if width(r) >= 10 && height(r) >= 10 {
        aa_square(
            dc,
            cx - 5,
            y - 5,
            10,
            thumb_color,
            |px, py| {
                if px >= left && px < right && py >= y - 1 && py < y + 2 {
                    if enabled && px < cx {
                        if p.rail_needs_edge && py == y - 1 {
                            p.emphasis
                        } else {
                            p.accent
                        }
                    } else {
                        p.channel
                    }
                } else {
                    p.chrome
                }
            },
            |px, py| (px - 5.0).powi(2) + (py - 5.0).powi(2) <= 4.45f32.powi(2),
        );
    }
    if enabled && GetFocus() == h {
        let focus = inset(r, 2);
        if width(focus) > 1 && height(focus) > 1 {
            DrawFocusRect(dc, &focus);
        }
    }
}
unsafe fn draw_button(item: &DRAWITEMSTRUCT, playing: bool, muted: bool, fullscreen: bool) {
    if item.hDC == 0 {
        return;
    }
    let Some(action) = Controls::button_action(item.CtlID) else {
        return;
    };
    let p = theme::current().palette();
    let d = item.hDC;
    let r = item.rcItem;
    let saved = SaveDC(d);
    fill(d, r, p.chrome);
    let disabled = item.itemState & ODS_DISABLED != 0;
    let pushed = item.itemState & ODS_SELECTED != 0;
    let focused = item.itemState & ODS_FOCUS != 0;
    let hovered = item.itemState & ODS_HOTLIGHT != 0;
    let inner = inset(r, 1);
    let flat_volume = action == Action::Mute;
    let bg = if disabled {
        p.chrome
    } else if pushed {
        p.pressed
    } else if hovered {
        p.hover
    } else if flat_volume {
        p.chrome
    } else {
        p.button
    };
    fill(d, inner, bg);
    if !disabled && (!flat_volume || pushed || hovered || focused) {
        outline(
            d,
            inner,
            if focused {
                p.emphasis
            } else if hovered {
                p.hover_border
            } else {
                p.line
            },
        );
    }
    let c = if disabled { p.disabled } else { p.text };
    if width(r) >= 18 && height(r) >= 18 {
        let delta = if pushed { 1 } else { 0 };
        let x = (r.left + r.right) / 2 + delta;
        let y = (r.top + r.bottom) / 2 + delta;
        draw_action_glyph(d, x, y, action, playing, muted, fullscreen, c, bg);
    }
    if focused
        && item.itemState & ODS_NOFOCUSRECT == 0
        && !disabled
        && width(r) > 7
        && height(r) > 7
    {
        let f = inset(r, 4);
        DrawFocusRect(d, &f);
    }
    if saved != 0 {
        RestoreDC(d, saved);
    }
}
unsafe fn paint_trackbar_client(h: HWND, dc: HDC) {
    if dc == 0 {
        return;
    }
    let mut r: RECT = std::mem::zeroed();
    if GetClientRect(h, &mut r) != 0 {
        draw_trackbar(dc, h, r);
    }
}
unsafe fn draw_trackbar(dc: HDC, h: HWND, r: RECT) {
    if dc == 0 || h == 0 || width(r) == 0 || height(r) == 0 {
        return;
    }
    let p = theme::current().palette();
    let saved = SaveDC(dc);
    fill(dc, r, p.chrome);
    let mut channel: RECT = std::mem::zeroed();
    let mut thumb: RECT = std::mem::zeroed();
    SendMessageW(
        h,
        TBM_GETCHANNELRECT,
        0,
        (&mut channel as *mut RECT) as isize,
    );
    SendMessageW(h, TBM_GETTHUMBRECT, 0, (&mut thumb as *mut RECT) as isize);
    channel = offset(channel, r.left, r.top);
    thumb = offset(thumb, r.left, r.top);
    let enabled = IsWindowEnabled(h) != 0;
    let y = (r.top + r.bottom) / 2;
    let left = channel.left.clamp(r.left, r.right);
    let right = channel.right.clamp(left, r.right);
    let cx = ((thumb.left + thumb.right) / 2).clamp(left, right);
    IntersectClipRect(dc, r.left, r.top, r.right, r.bottom);
    draw_slim_trackbar(dc, h, r, left, right, cx, y, enabled, &p);
    if saved != 0 {
        RestoreDC(dc, saved);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    static LAST_COMMAND: AtomicU32 = AtomicU32::new(0);
    static SCROLLS: AtomicU32 = AtomicU32::new(0);
    static DRAW_PRE: AtomicU32 = AtomicU32::new(0);
    static DRAW_ITEM: AtomicU32 = AtomicU32::new(0);
    static DRAW_POST: AtomicU32 = AtomicU32::new(0);
    unsafe extern "system" fn test_wnd(h: HWND, m: u32, w: usize, l: isize) -> isize {
        match m {
            WM_COMMAND => {
                LAST_COMMAND.store(w as u32 & 0xffff, Ordering::Relaxed);
                0
            }
            WM_HSCROLL => {
                SCROLLS.fetch_add(1, Ordering::Relaxed);
                0
            }
            WM_DRAWITEM => {
                if l != 0 && Controls::draw_item_unbound(&*(l as *const DRAWITEMSTRUCT)) {
                    1
                } else {
                    DefWindowProcW(h, m, w, l)
                }
            }
            WM_NOTIFY => {
                let ptr = l as *const NMHDR;
                if let Some(head) = ptr.as_ref() {
                    if head.code == NM_CUSTOMDRAW && head.idFrom == SEEK_ID as usize {
                        let cd = &*(ptr as *const NMCUSTOMDRAW);
                        match cd.dwDrawStage {
                            CDDS_PREPAINT => {
                                DRAW_PRE.fetch_add(1, Ordering::Relaxed);
                            }
                            CDDS_ITEMPREPAINT => {
                                DRAW_ITEM.fetch_add(1, Ordering::Relaxed);
                            }
                            CDDS_POSTPAINT => {
                                DRAW_POST.fetch_add(1, Ordering::Relaxed);
                            }
                            _ => {}
                        }
                    }
                }
                Controls::notify_unbound(ptr).unwrap_or_else(|| DefWindowProcW(h, m, w, l))
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
    #[test]
    fn time_scaling_bounds() {
        assert_eq!(scaled_position(5_000, 10_000), 5_000);
        assert_eq!(scaled_position(-1, 100), 0);
        assert_eq!(scaled_position(i64::MAX, i64::MAX), SEEK_MAX);
        assert_eq!(scaled_position(100, 0), 0);
        assert_eq!(Controls::button_action(103), Some(Action::PlayPause));
        assert_eq!(Controls::button_action(333), None);
    }
    unsafe fn assert_full_slider_damage(h: HWND) {
        let mut client: RECT = std::mem::zeroed();
        assert_ne!(GetClientRect(h, &mut client), 0);
        let region = CreateRectRgn(0, 0, 0, 0);
        assert_ne!(region, 0);
        let kind = GetUpdateRgn(h, region, 0);
        let mut bounds: RECT = std::mem::zeroed();
        GetRgnBox(region, &mut bounds);
        // Repainting only thumb rectangles cannot update the continuous rail.
        let full = kind != NULLREGION
            && kind != 0
            && (bounds.left, bounds.top, bounds.right, bounds.bottom)
                == (client.left, client.top, client.right, client.bottom)
            && (client.left..client.right).all(|x| {
                PtInRegion(region, x, client.top) != 0
                    && PtInRegion(region, x, (client.top + client.bottom) / 2) != 0
                    && PtInRegion(region, x, client.bottom - 1) != 0
            });
        DeleteObject(region);
        assert!(full,"changed native slider must damage entire client; kind={kind}, damage=({},{},{},{}), client=({},{},{},{})",
            bounds.left,bounds.top,bounds.right,bounds.bottom,
            client.left,client.top,client.right,client.bottom);
    }
    #[test]
    fn actual_native_controls() {
        unsafe {
            let original = theme::current();
            theme::set(theme::Theme::dark());
            let p = theme::current().palette();
            let inst = GetModuleHandleW(null());
            let cls = wide("PrismSyntheticControlsTest");
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(test_wnd);
            wc.hInstance = inst;
            wc.lpszClassName = cls.as_ptr();
            assert_ne!(RegisterClassW(&wc), 0);
            let parent = CreateWindowExW(
                0,
                cls.as_ptr(),
                wide("Synthetic controls").as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                -20000,
                -20000,
                920,
                650,
                0,
                0,
                inst,
                null(),
            );
            assert_ne!(parent, 0);
            struct Parent(HWND);
            impl Drop for Parent {
                fn drop(&mut self) {
                    unsafe {
                        DestroyWindow(self.0);
                    }
                }
            }
            let guard = Parent(parent);
            let c = Controls::new(parent).expect("native controls");
            c.resize(&crate::ui::layout(900, 600));
            ShowWindow(parent, SW_SHOWNA);
            for (id, a) in IDS.into_iter().zip(ACTIONS) {
                let h = GetDlgItem(parent, id as i32);
                assert_eq!(c.button_hwnd(a), Some(h));
                assert!(native_class(h, "button"));
                assert!(GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_TABSTOP != 0);
            }
            for (h, id, max) in [
                (c.seek, SEEK_ID, SEEK_MAX),
                (c.volume, VOLUME_ID, VOLUME_MAX),
            ] {
                assert_eq!(GetDlgItem(parent, id as i32), h);
                assert!(native_class(h, "msctls_trackbar32"));
                assert!(GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_TABSTOP != 0);
                assert_eq!(SendMessageW(h, TBM_GETRANGEMAX, 0, 0), max as isize);
            }
            assert_eq!(IsWindowEnabled(c.seek), 0);
            let open = c.button_hwnd(Action::Open).unwrap();
            SetFocus(open);
            c.resize(&crate::ui::layout_mode(900, 600, false, false));
            for h in c.buttons.into_iter().chain([c.seek, c.volume]) {
                assert_eq!(GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_VISIBLE, 0);
                assert_ne!(GetFocus(), h);
            }
            c.resize(&crate::ui::layout_mode(420, 180, true, true));
            for h in c.buttons.into_iter().chain([c.seek, c.volume]) {
                assert_ne!(GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_VISIBLE, 0);
            }
            assert_eq!(IsWindowEnabled(c.seek), 0);
            c.resize(&crate::ui::layout(900, 600));
            SendMessageW(open, BM_CLICK, 0, 0);
            assert_eq!(LAST_COMMAND.load(Ordering::Relaxed), 101);
            let before = SCROLLS.load(Ordering::Relaxed);
            c.sync(
                true, true, true, true, true, 2500, 10000, 42, false, true, true,
            );
            assert_ne!(IsWindowEnabled(c.seek), 0);
            assert_eq!(c.slider_position(c.seek), 2500);
            assert_eq!(c.slider_position(c.volume), 42);
            assert_eq!(c.seek_ms(10_000), 2500);
            // Losing seekability during playback must not strand keyboard focus
            // on a disabled child (or nowhere). Return it to the player.
            SetFocus(c.seek);
            assert_eq!(GetFocus(), c.seek);
            c.sync(
                false, false, false, false, false, 0, 0, 42, false, false, false,
            );
            assert_eq!(IsWindowEnabled(c.seek), 0);
            assert_eq!(
                GetFocus(),
                parent,
                "disabled focused seek lost player keyboard focus"
            );
            c.sync(
                true, true, true, true, true, 2500, 10000, 42, false, true, true,
            );
            assert_eq!(c.slider_position(c.seek), 2500);
            let previous = c.button_hwnd(Action::Prev).unwrap();
            SetFocus(previous);
            assert_eq!(GetFocus(), previous);
            c.sync(
                true, true, true, true, true, 2500, 10000, 42, false, false, true,
            );
            assert_eq!(IsWindowEnabled(previous), 0);
            assert_eq!(
                GetFocus(),
                parent,
                "disabled focused previous button lost player keyboard focus"
            );
            c.sync(
                true, true, true, true, true, 2500, 10000, 42, false, true, true,
            );
            // Disabling a different button must not steal focus from Play.
            let play_focus = c.button_hwnd(Action::PlayPause).unwrap();
            SetFocus(play_focus);
            c.sync(
                true, true, true, true, true, 2500, 10000, 42, false, false, true,
            );
            assert_eq!(GetFocus(), play_focus);
            c.sync(
                true, true, true, true, true, 2500, 10000, 42, false, true, true,
            );
            // Playback updates drive the actual child through Controls::sync.
            // Start with no pending repaint; both a large jump and its reversal
            // must invalidate the full native client, not only its two thumbs.
            ValidateRect(c.seek, null());
            c.sync(
                true, true, true, true, true, 6800, 10000, 42, false, true, true,
            );
            assert_eq!(c.slider_position(c.seek), 6800);
            assert_full_slider_damage(c.seek);
            ValidateRect(c.seek, null());
            c.sync(
                true, true, true, true, true, 2500, 10000, 42, false, true, true,
            );
            assert_eq!(c.slider_position(c.seek), 2500);
            assert_full_slider_damage(c.seek);
            c.sync(
                true, true, true, true, true, 7500, 10000, 42, true, true, true,
            );
            assert_eq!(c.slider_position(c.seek), 2500);
            assert_eq!(
                SCROLLS.load(Ordering::Relaxed),
                before,
                "programmatic sync does not notify"
            );
            let play = c.button_hwnd(Action::PlayPause).unwrap();
            let mut txt = [0u16; 32];
            let n = GetWindowTextW(play, txt.as_mut_ptr(), 32);
            assert_eq!(String::from_utf16_lossy(&txt[..n as usize]), "Pause");
            SendMessageW(play, BM_CLICK, 0, 0);
            assert_eq!(LAST_COMMAND.load(Ordering::Relaxed), 103);
            ValidateRect(c.seek, null());
            SendMessageW(c.seek, WM_KEYDOWN, 0x27, 0); // native Right arrow
            assert!(c.slider_position(c.seek) > 2500);
            assert_full_slider_damage(c.seek);
            assert!(SCROLLS.load(Ordering::Relaxed) > before);
            // Explicit unchanged synchronization is cheap; direct native redraw
            // requests and actual dragging also cover the entire rail.
            let position = c.slider_position(c.seek);
            ValidateRect(c.seek, null());
            c.sync(
                true,
                true,
                true,
                true,
                true,
                position as i64,
                10000,
                42,
                false,
                true,
                true,
            );
            assert_eq!(GetUpdateRect(c.seek, std::ptr::null_mut(), 0), 0);
            SendMessageW(c.seek, TBM_SETPOS, 1, 4000);
            assert_full_slider_damage(c.seek);
            let mut sr: RECT = std::mem::zeroed();
            let mut sh: RECT = std::mem::zeroed();
            GetClientRect(c.seek, &mut sr);
            SendMessageW(c.seek, TBM_GETTHUMBRECT, 0, (&mut sh as *mut RECT) as isize);
            let xy = |x: i32, y: i32| ((x as u16 as usize) | ((y as u16 as usize) << 16)) as isize;
            let tx = (sh.left + sh.right) / 2;
            let ty = (sh.top + sh.bottom) / 2;
            SendMessageW(c.seek, WM_LBUTTONDOWN, 1, xy(tx, ty));
            ValidateRect(c.seek, null());
            SendMessageW(c.seek, WM_MOUSEMOVE, 1, xy(tx + (sr.right - tx) / 2, ty));
            let drag_pos = c.slider_position(c.seek);
            let captured = GetCapture() == c.seek;
            // Always release the native test drag before asserting results.
            let damage = CreateRectRgn(0, 0, 0, 0);
            let damage_kind = GetUpdateRgn(c.seek, damage, 0);
            let drag_full = damage_kind != NULLREGION
                && (sr.left..sr.right).all(|x| PtInRegion(damage, x, ty) != 0);
            DeleteObject(damage);
            SendMessageW(c.seek, WM_LBUTTONUP, 0, xy(tx + (sr.right - tx) / 2, ty));
            assert!(
                captured && drag_pos > 4000,
                "actual native drag must move the thumb: {drag_pos}, captured={captured}"
            );
            assert!(
                drag_full,
                "native drag must invalidate full continuous rail"
            );
            let dc = GetDC(parent);
            let mem = CreateCompatibleDC(dc);
            let bmp = CreateCompatibleBitmap(dc, 900, 600);
            ReleaseDC(parent, dc);
            assert_ne!(mem, 0);
            assert_ne!(bmp, 0);
            let old = SelectObject(mem, bmp);
            let layout = crate::ui::layout(900, 600);
            // Verify real native thumb travel against logical position, not merely
            // against whatever rectangle the control happened to report. Our
            // previous no-redraw flag could leave the thumb stranded at x=0.
            let thumb_x = |h: HWND| {
                let mut th: RECT = std::mem::zeroed();
                SendMessageW(h, TBM_GETTHUMBRECT, 0, (&mut th as *mut RECT) as isize);
                (th.left + th.right) / 2
            };
            c.sync(
                true, true, true, true, true, 0, 10000, 42, false, true, true,
            );
            let min_x = thumb_x(c.seek);
            c.sync(
                true, true, true, true, true, 10000, 10000, 42, false, true, true,
            );
            let max_x = thumb_x(c.seek);
            assert!(
                max_x - min_x > width(layout.seek) / 2,
                "native thumb endpoints did not move"
            );
            // Reuse the same surface and apply the actual pending damage region
            // for each playback step; never clear the prior rail between
            // positions. Both native print entry points are authoritative.
            for (step, pos) in [2300, 2875, 3910, 3980, 8200, 4600, 4550, 10000, 0, 2500]
                .into_iter()
                .enumerate()
            {
                ValidateRect(c.seek, null());
                c.sync(
                    true, true, true, true, true, pos, 10000, 42, false, true, true,
                );
                assert_full_slider_damage(c.seek);
                let region = CreateRectRgn(0, 0, 0, 0);
                assert_ne!(GetUpdateRgn(c.seek, region, 0), NULLREGION);
                SelectClipRgn(mem, region);
                let before_pre = DRAW_PRE.load(Ordering::Relaxed);
                let before_post = DRAW_POST.load(Ordering::Relaxed);
                SendMessageW(
                    c.seek,
                    if step % 2 == 0 {
                        WM_PRINTCLIENT
                    } else {
                        WM_PRINT
                    },
                    mem as usize,
                    PRF_CLIENT as isize,
                );
                SelectClipRgn(mem, 0);
                DeleteObject(region);
                ValidateRect(c.seek, null());
                assert_eq!(
                    DRAW_PRE.load(Ordering::Relaxed),
                    before_pre,
                    "child print must not delegate to stock custom draw"
                );
                assert_eq!(DRAW_POST.load(Ordering::Relaxed), before_post);
                let mut channel: RECT = std::mem::zeroed();
                let mut thumb: RECT = std::mem::zeroed();
                SendMessageW(
                    c.seek,
                    TBM_GETCHANNELRECT,
                    0,
                    (&mut channel as *mut RECT) as isize,
                );
                SendMessageW(
                    c.seek,
                    TBM_GETTHUMBRECT,
                    0,
                    (&mut thumb as *mut RECT) as isize,
                );
                let cx = ((thumb.left + thumb.right) / 2).clamp(channel.left, channel.right);
                let expected = min_x + (((max_x - min_x) as i64 * pos + 5000) / 10000) as i32;
                assert!(
                    (cx - expected).abs() <= 2,
                    "native thumb geometry stale: pos={pos}, actual={cx}, expected={expected}"
                );
                let y = (sr.top + sr.bottom) / 2;
                for x in channel.left..channel.right {
                    if (x - cx).abs() <= 6 {
                        continue;
                    }
                    assert_eq!(
                        GetPixel(mem, x, y),
                        if x < cx { p.accent } else { p.channel },
                        "stale rail at position {pos}, x={x}, cx={cx}"
                    );
                }
            }
            c.paint_preview(mem, &layout);
            // Every real button's normal glyph has antialiased edge pixels.
            for (i, r) in [
                layout.open,
                layout.prev,
                layout.play_pause,
                layout.stop,
                layout.next,
                layout.mute,
                layout.fullscreen,
                layout.settings,
            ]
            .into_iter()
            .enumerate()
            {
                let mut di: DRAWITEMSTRUCT = std::mem::zeroed();
                di.CtlType = ODT_BUTTON;
                di.CtlID = IDS[i];
                di.hwndItem = c.buttons[i];
                di.hDC = mem;
                di.rcItem = r;
                draw_button(&di, false, false, false);
                let bg = if i == 5 { p.chrome } else { p.button };
                let x = (r.left + r.right) / 2;
                let y = (r.top + r.bottom) / 2;
                let mut full = false;
                let mut soft = false;
                for yy in y - 8..y + 8 {
                    for xx in x - 8..x + 8 {
                        let v = GetPixel(mem, xx, yy);
                        full |= v == p.text;
                        soft |= v != p.text && v != bg && v != 0xffffffff;
                    }
                }
                assert!(full && soft, "glyph {i} missing antialias coverage");
            }
            // Real native owner-draw pixels: a flat mute button has no default
            // border. Its speaker contains soft AA edges.
            let mute = c.button_hwnd(Action::Mute).unwrap();
            let mut item: DRAWITEMSTRUCT = std::mem::zeroed();
            item.CtlType = ODT_BUTTON;
            item.CtlID = 106;
            item.hwndItem = mute;
            item.hDC = mem;
            item.rcItem = layout.mute;
            draw_button(&item, false, false, false);
            assert_eq!(
                GetPixel(mem, layout.mute.left + 1, layout.mute.top + 1),
                p.chrome
            );
            let mx = (layout.mute.left + layout.mute.right) / 2;
            let my = (layout.mute.top + layout.mute.bottom) / 2;
            let mut unmuted = Vec::new();
            for yy in my - 8..my + 8 {
                for xx in mx - 8..mx + 8 {
                    unmuted.push(GetPixel(mem, xx, yy));
                }
            }
            assert!(unmuted.iter().any(|pixel| *pixel == p.text));
            assert!(unmuted
                .iter()
                .any(|pixel| *pixel != p.chrome && *pixel != p.text && *pixel != 0xffffffff));
            draw_button(&item, false, true, false);
            assert!(unmuted.iter().enumerate().any(|(i, p)| GetPixel(
                mem,
                mx - 8 + (i % 16) as i32,
                my - 8 + (i / 16) as i32
            ) != *p));
            item.itemState = ODS_FOCUS;
            draw_button(&item, false, true, false);
            assert_eq!(
                GetPixel(mem, layout.mute.left + 2, layout.mute.top + 1),
                p.accent
            );
            // Native thumb coordinates drive matching 9px AA knobs and 3px rails.
            draw_trackbar(mem, c.volume, layout.volume);
            let mut thumb: RECT = std::mem::zeroed();
            SendMessageW(
                c.volume,
                TBM_GETTHUMBRECT,
                0,
                (&mut thumb as *mut RECT) as isize,
            );
            let vx = layout.volume.left + (thumb.left + thumb.right) / 2;
            let vy = (layout.volume.top + layout.volume.bottom) / 2;
            assert_eq!(GetPixel(mem, vx, vy), p.thumb);
            assert_eq!(GetPixel(mem, vx - 5, vy - 5), p.chrome);
            assert_ne!(GetPixel(mem, vx - 1, vy - 4), p.chrome);
            assert_eq!(GetPixel(mem, vx, vy - 6), p.chrome);
            assert_eq!(GetPixel(mem, vx - 8, vy), p.accent);
            assert_eq!(GetPixel(mem, vx + 8, vy), p.channel);
            assert_eq!(GetPixel(mem, vx - 8, vy - 2), p.chrome);
            assert_ne!(
                GetPixel(mem, layout.open.left + 4, layout.open.top + 4),
                0xffffffff
            );
            // The seek trackbar now uses the same thin native-coordinate rail
            // and small round thumb as volume.
            draw_trackbar(mem, c.seek, layout.seek);
            let mut sth: RECT = std::mem::zeroed();
            SendMessageW(
                c.seek,
                TBM_GETTHUMBRECT,
                0,
                (&mut sth as *mut RECT) as isize,
            );
            let sx = layout.seek.left + (sth.left + sth.right) / 2;
            let sy = (layout.seek.top + layout.seek.bottom) / 2;
            assert_eq!(GetPixel(mem, sx, sy), p.thumb);
            assert_eq!(GetPixel(mem, sx - 8, sy), p.accent);
            assert_eq!(GetPixel(mem, sx - 8, sy - 2), p.chrome);
            // Exercise the same native owner-draw and custom-draw functions
            // after live palette switches; controls are still the same HWNDs.
            theme::set(theme::Theme::light());
            c.redraw_theme();
            c.paint_preview(mem, &layout);
            let light = theme::current().palette();
            assert_eq!(
                GetPixel(mem, layout.open.left + 1, layout.open.top + 1),
                light.line
            );
            assert_eq!(
                GetPixel(mem, layout.mute.left + 1, layout.mute.top + 1),
                light.chrome
            );
            assert_eq!(GetPixel(mem, vx - 8, vy), light.accent);
            let chosen = theme::rgb(176, 63, 117);
            theme::set(theme::Theme {
                mode: theme::Mode::Light,
                accent: chosen,
            });
            c.redraw_theme();
            draw_trackbar(mem, c.volume, layout.volume);
            assert_eq!(GetPixel(mem, vx - 8, vy), chosen);
            assert_eq!(c.button_hwnd(Action::Open), Some(open));
            assert_eq!(c.slider_position(c.volume), 42);
            theme::set(original);
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            drop(c);
            assert_eq!(IsWindow(open), 0);
            assert_eq!(IsWindow(play), 0);
            drop(guard);
        }
    }
}

//! Video-first native Win32 parent rendering. Real child HWND buttons and
//! trackbars own their visuals and interactions; this paints only the scene,
//! graphite transport background, separator lines and native GDI status text.
use crate::{
    artwork::Artwork,
    theme::{self, rgb, Palette},
};
use windows_sys::Win32::Foundation::{COLORREF, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    Prev,
    PlayPause,
    Stop,
    Next,
    Fullscreen,
    Mute,
    Settings,
    Seek,
    Volume,
    RemoveRow(usize),
    None,
}

const fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}
const EMPTY: RECT = rect(0, 0, 0, 0);
fn width(r: RECT) -> i32 {
    (r.right - r.left).max(0)
}
fn height(r: RECT) -> i32 {
    (r.bottom - r.top).max(0)
}
fn center(r: RECT) -> (i32, i32) {
    ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
}

pub struct Layout {
    pub client: RECT,
    pub footer: RECT,
    pub video: RECT,
    pub footer_visible: bool,
    compact: bool,
    pub seek: RECT,
    pub volume: RECT,
    pub open: RECT,
    pub prev: RECT,
    pub play_pause: RECT,
    pub stop: RECT,
    pub next: RECT,
    pub fullscreen: RECT,
    pub mute: RECT,
    pub settings: RECT,
    time_elapsed: RECT,
    time_total: RECT,
    volume_value: RECT,
    status: RECT,
}
pub fn layout(w: i32, h: i32) -> Layout {
    layout_mode(w, h, true, false)
}
pub fn layout_mode(w: i32, h: i32, footer_visible: bool, compact: bool) -> Layout {
    let w = w.max(0);
    let h = h.max(0);
    let client = rect(0, 0, w, h);
    // During minimize/startup or a transient undersized native resize, the
    // normal transport cannot fit. Never expose overlapping/off-client HWNDs;
    // restore them automatically on the next usable size.
    let footer_visible = footer_visible && w >= 240 && h >= 112;
    if !footer_visible {
        // Zero native-child rectangles are intentional; resize hides the HWNDs.
        return Layout {
            client,
            video: client,
            footer: rect(0, h, w, h),
            footer_visible,
            compact,
            seek: EMPTY,
            volume: EMPTY,
            open: EMPTY,
            prev: EMPTY,
            play_pause: EMPTY,
            stop: EMPTY,
            next: EMPTY,
            fullscreen: EMPTY,
            mute: EMPTY,
            settings: EMPTY,
            time_elapsed: EMPTY,
            time_total: EMPTY,
            volume_value: EMPTY,
            status: EMPTY,
        };
    }
    // Normal and compact clients preserve the same 64-pixel native transport.
    let footer_h = 64.min(h / 2);
    let fy = h - footer_h;
    let video = rect(0, 0, w, fy);
    let footer = rect(0, fy, w, h);
    let tw = if w >= 600 {
        88
    } else if w >= 400 {
        76
    } else {
        (w / 6).min(70)
    };
    let seek = rect(
        tw,
        fy + 2.min(footer_h / 6),
        w - tw,
        fy + (footer_h * 25 / 64),
    );
    let time_elapsed = rect(8.min(w / 14), seek.top, (tw - 8).max(0), seek.bottom);
    let time_total = rect(
        (w - tw + 8).min(w),
        seek.top,
        w - 8.min(w / 14),
        seek.bottom,
    );

    let top = fy + footer_h * 7 / 16;
    let bottom = (h - 4.min(footer_h / 9)).max(top);
    let pad = 8.min(w / 20);
    let unit = (w / 13).clamp(1, 32);
    let gap = (w / 200).clamp(1, 3);
    let open = rect(pad, top, pad + unit, bottom);
    let prev = rect(
        open.right + gap * 3,
        top,
        open.right + gap * 3 + unit,
        bottom,
    );
    let play_pause = rect(prev.right + gap, top, prev.right + gap + unit, bottom);
    let stop = rect(
        play_pause.right + gap,
        top,
        play_pause.right + gap + unit,
        bottom,
    );
    let next = rect(stop.right + gap, top, stop.right + gap + unit, bottom);
    let settings = rect(w - pad - unit, top, w - pad, bottom);
    let fullscreen = rect(settings.left - gap - unit, top, settings.left - gap, bottom);
    // Treat speaker, rail and value as one compact group, with a larger
    // visual break before the unrelated fullscreen control.
    let fullscreen_gap = if w >= 600 { 10 } else { 6 };
    let mute_gap = 2;
    let leading_gap = if w >= 600 { 8 } else { 3 };
    let right_space =
        (fullscreen.left - next.right - fullscreen_gap - unit - mute_gap - leading_gap).max(0);
    // Keep room for "100%" at the same position as "0%", even on compact
    // clients. Drop the label only when it would leave an impractically short rail.
    let value_w = if right_space >= 36 + 1 + 48 { 36 } else { 0 };
    let value_gap = if value_w > 0 { 1 } else { 0 };
    let volume_w = (right_space - value_w - value_gap).clamp(0, 104);
    let group_right = fullscreen.left - fullscreen_gap;
    let value_left = group_right - value_w;
    let volume_right = value_left - value_gap;
    let volume = rect(volume_right - volume_w, top, volume_right, bottom);
    let volume_value = rect(value_left, top, group_right, bottom);
    let mute = rect(
        volume.left - mute_gap - unit,
        top,
        volume.left - mute_gap,
        bottom,
    );
    let status = rect(
        next.right + 12,
        top,
        (mute.left - 12).max(next.right + 12),
        bottom,
    );
    Layout {
        client,
        footer,
        video,
        footer_visible,
        compact,
        seek,
        volume,
        open,
        prev,
        play_pause,
        stop,
        next,
        fullscreen,
        mute,
        settings,
        time_elapsed,
        time_total,
        volume_value,
        status,
    }
}

pub struct View<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    pub format: &'a str,
    pub artwork: Option<&'a Artwork>,
    pub seeking: bool,
    pub audio_only: bool,
    pub status: &'a str,
    pub playing: bool,
    pub active: bool,
    pub video_visible: bool,
    pub time: i64,
    pub duration: i64,
    pub volume: i32,
    pub muted: bool,
    pub rate: f32,
}
const BLACK: COLORREF = rgb(0, 0, 0);

unsafe fn fill(hdc: HDC, r: RECT, color: COLORREF) {
    if width(r) == 0 || height(r) == 0 {
        return;
    }
    let br = CreateSolidBrush(color);
    if br != 0 {
        FillRect(hdc, &r, br);
        DeleteObject(br);
    }
}
unsafe fn ring(hdc: HDC, x: i32, y: i32, r: i32, c: COLORREF) {
    let pen = CreatePen(PS_SOLID, 1, c);
    if pen == 0 {
        return;
    }
    let oldpen = SelectObject(hdc, pen);
    let oldbr = SelectObject(hdc, GetStockObject(NULL_BRUSH));
    Ellipse(hdc, x - r, y - r, x + r + 1, y + r + 1);
    SelectObject(hdc, oldbr);
    SelectObject(hdc, oldpen);
    DeleteObject(pen);
}
unsafe fn font(name: &str, size: i32, weight: i32) -> HFONT {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    CreateFontW(
        -size,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        CLEARTYPE_QUALITY as u32,
        0,
        wide.as_ptr(),
    )
}
struct Fonts {
    normal: HFONT,
    small: HFONT,
    title: HFONT,
    mini_title: HFONT,
    mono: HFONT,
    volume: HFONT,
}
impl Fonts {
    unsafe fn new() -> Self {
        Self {
            normal: font("Segoe UI", 14, 400),
            small: font("Segoe UI", 12, 400),
            title: font("Segoe UI", 18, 500),
            mini_title: font("Segoe UI", 16, 500),
            mono: font("Consolas", 13, 400),
            volume: font("Segoe UI", 13, 500),
        }
    }
    unsafe fn release(&self) {
        for f in [
            self.normal,
            self.small,
            self.title,
            self.mini_title,
            self.mono,
            self.volume,
        ] {
            if f != 0 {
                DeleteObject(f);
            }
        }
    }
}
unsafe fn text(hdc: HDC, r: RECT, s: &str, f: HFONT, col: COLORREF, align: u32) {
    if width(r) < 1 || height(r) < 1 || s.is_empty() {
        return;
    }
    let utf: Vec<u16> = s
        .chars()
        .take(2048)
        .flat_map(|ch| {
            let mut buf = [0u16; 2];
            let n = ch.encode_utf16(&mut buf).len();
            buf.into_iter().take(n)
        })
        .collect();
    let old = if f != 0 { SelectObject(hdc, f) } else { 0 };
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, col);
    let mut r = r;
    DrawTextW(
        hdc,
        utf.as_ptr(),
        utf.len() as i32,
        &mut r,
        align | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    if old != 0 {
        SelectObject(hdc, old);
    }
}
fn timestamp(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    if s >= 3600 {
        format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}
unsafe fn draw_empty(hdc: HDC, l: &Layout, v: &View, f: &Fonts, p: &Palette) {
    let r = l.video;
    if width(r) < 150 || height(r) < 85 {
        return;
    }
    let (_, y) = center(r);
    let status =
        if v.status.is_empty() || v.status.ends_with("Ready") || v.status == "No file selected" {
            "No media loaded"
        } else {
            v.status
        };
    text(
        hdc,
        rect(r.left + 14, y - 20, r.right - 14, y + 3),
        status,
        f.normal,
        p.muted,
        DT_CENTER,
    );
    text(
        hdc,
        rect(r.left + 14, y + 4, r.right - 14, y + 26),
        "Ctrl+O to open a file",
        f.small,
        p.dim,
        DT_CENTER,
    );
}
/// Compact thumbnail and metadata, not a second application screen.
struct AudioLayout {
    cover: RECT,
    info: RECT,
    wide: bool,
}
fn audio_layout(r: RECT, compact: bool) -> AudioLayout {
    let w = width(r);
    let h = height(r);
    let (x, y) = center(r);
    if compact && w >= 280 && h >= 76 {
        let side = if h >= 100 { 72 } else { 56 };
        let gap = 12;
        let info_w = (w - side - gap - 28).clamp(150, 300);
        let left = x - (side + gap + info_w) / 2;
        let top = y - side / 2;
        AudioLayout {
            cover: rect(left, top, left + side, top + side),
            info: rect(
                left + side + gap,
                (y - 50).max(r.top),
                left + side + gap + info_w,
                (y + 50).min(r.bottom),
            ),
            wide: true,
        }
    } else if w >= 360 && h >= 138 {
        let side = if w >= 600 && h >= 150 { 112 } else { 96 };
        let gap = 16;
        let info_w = (w - side - gap - 34).clamp(180, 348);
        let left = x - (side + gap + info_w) / 2;
        let top = y - side / 2;
        AudioLayout {
            cover: rect(left, top, left + side, top + side),
            info: rect(
                left + side + gap,
                (y - 55).max(r.top),
                left + side + gap + info_w,
                (y + 55).min(r.bottom),
            ),
            wide: true,
        }
    } else {
        AudioLayout {
            cover: EMPTY,
            info: rect(
                r.left + 12,
                (y - 55).max(r.top),
                r.right - 12,
                (y + 55).min(r.bottom),
            ),
            wide: false,
        }
    }
}
fn fit_cover(dst: RECT, sw: i32, sh: i32) -> RECT {
    if sw <= 0 || sh <= 0 || width(dst) == 0 || height(dst) == 0 {
        return EMPTY;
    }
    let dw = width(dst);
    let dh = height(dst);
    let (fw, fh) = if (sw as i64) * (dh as i64) > (sh as i64) * (dw as i64) {
        (dw, ((sh as i64) * (dw as i64) / (sw as i64)).max(1) as i32)
    } else {
        (((sw as i64) * (dh as i64) / (sh as i64)).max(1) as i32, dh)
    };
    let (x, y) = center(dst);
    rect(x - fw / 2, y - fh / 2, x - fw / 2 + fw, y - fh / 2 + fh)
}
unsafe fn draw_cover(hdc: HDC, dst: RECT, art: Option<&Artwork>, p: &Palette) {
    if width(dst) < 3 || height(dst) < 3 {
        return;
    }
    fill(hdc, dst, p.line);
    let inner = rect(dst.left + 1, dst.top + 1, dst.right - 1, dst.bottom - 1);
    // Bounded opaque BGRA from the local decoder, checked at the GDI boundary.
    if let Some(a) = art.filter(|a| {
        (1..=384).contains(&a.width)
            && (1..=384).contains(&a.height)
            && (a.width as usize)
                .checked_mul(a.height as usize)
                .and_then(|n| n.checked_mul(4))
                == Some(a.pixels.len())
    }) {
        fill(hdc, inner, p.scene);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = a.width;
        info.bmiHeader.biHeight = -a.height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let fit = fit_cover(inner, a.width, a.height);
        let old_mode = SetStretchBltMode(hdc, HALFTONE);
        let mut old_brush = POINT { x: 0, y: 0 };
        SetBrushOrgEx(hdc, 0, 0, &mut old_brush);
        let n = StretchDIBits(
            hdc,
            fit.left,
            fit.top,
            width(fit),
            height(fit),
            0,
            0,
            a.width,
            a.height,
            a.pixels.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        if old_mode != 0 {
            SetStretchBltMode(hdc, old_mode);
        }
        SetBrushOrgEx(hdc, old_brush.x, old_brush.y, std::ptr::null_mut());
        if n > 0 {
            return;
        }
    }
    // Conventional neutral disc placeholder when no cover exists.
    fill(hdc, inner, p.cover_bg);
    let (x, y) = center(inner);
    let radius = width(inner).min(height(inner)) * 31 / 100;
    ring(hdc, x, y, radius, p.cover_ring);
    if radius >= 12 {
        ring(hdc, x, y, radius * 74 / 100, p.cover_inner_ring);
        ring(hdc, x, y, 3, p.muted);
    }
}
unsafe fn draw_audio(hdc: HDC, l: &Layout, v: &View, f: &Fonts, p: &Palette) {
    if width(l.video) < 150 || height(l.video) < 80 {
        return;
    }
    let a = audio_layout(l.video, l.compact);
    draw_cover(hdc, a.cover, v.artwork, p);
    let r = a.info;
    let title = if v.title.is_empty() {
        "Local audio"
    } else {
        v.title
    };
    let status = if v.seeking {
        "Seeking"
    } else if v.status.is_empty() {
        if v.playing {
            "Playing"
        } else {
            "Paused"
        }
    } else {
        v.status
    };
    let align = if a.wide { DT_LEFT } else { DT_CENTER };
    let title_h = if l.compact { 21 } else { 24 };
    let artist_h = if l.compact { 17 } else { 20 };
    let line_h = if l.compact { 16 } else { 18 };
    // Unavailable fields are omitted, not filled with fictional metadata.
    let mut total = title_h + line_h + 5;
    if !v.artist.is_empty() {
        total += artist_h;
    }
    if !v.album.is_empty() {
        total += line_h;
    }
    if !v.format.is_empty() {
        total += line_h;
    }
    let mut y = r.top + (height(r) - total).max(0) / 2;
    let mut row = |h: i32| {
        let rs = rect(r.left, y, r.right, (y + h).min(r.bottom));
        y = (y + h).min(r.bottom);
        rs
    };
    text(
        hdc,
        row(title_h),
        title,
        if l.compact { f.mini_title } else { f.title },
        p.text,
        align,
    );
    if !v.artist.is_empty() {
        text(hdc, row(artist_h), v.artist, f.normal, p.text, align);
    }
    if !v.album.is_empty() {
        text(hdc, row(line_h), v.album, f.normal, p.muted, align);
    }
    if !v.format.is_empty() {
        text(hdc, row(line_h), v.format, f.small, p.dim, align);
    }
    let _ = row(5);
    // The transport already displays elapsed and total time. Keep this surface
    // static across time-only ticks so decoding/painting art is not repeated.
    text(
        hdc,
        row(line_h),
        status,
        f.small,
        if v.seeking { p.emphasis } else { p.muted },
        align,
    );
}
unsafe fn draw_pending(hdc: HDC, l: &Layout, v: &View, f: &Fonts, p: &Palette) {
    let r = l.video;
    if width(r) < 100 || height(r) < 60 {
        return;
    }
    let (_, y) = center(r);
    let detail = if v.status.is_empty() {
        "Opening media"
    } else {
        v.status
    };
    text(
        hdc,
        rect(r.left + 16, y - 14, r.right - 16, y + 14),
        detail,
        f.normal,
        p.muted,
        DT_CENTER,
    );
}
/// Draw the parent black playback area and transport background/labels only.
/// WS_CLIPCHILDREN keeps real media/control child windows out of the paint region.
pub unsafe fn paint(hdc: HDC, l: &Layout, v: &View) {
    if hdc == 0 || width(l.client) == 0 || height(l.client) == 0 {
        return;
    }
    let saved = SaveDC(hdc);
    let f = Fonts::new();
    let p = theme::current().palette();
    // A real video output is never tinted by the theme. Only the idle/audio
    // scene and actual native control chrome change color.
    fill(
        hdc,
        l.client,
        if v.active && v.video_visible {
            BLACK
        } else {
            p.scene
        },
    );
    if l.footer_visible {
        fill(hdc, l.footer, p.chrome);
        fill(
            hdc,
            rect(0, l.footer.top, l.client.right, l.footer.top + 1),
            p.line,
        );
    }
    // Playback ticks redraw only the footer. Don't rescale album art or rebuild
    // the static song presentation unless its actual client rectangle is dirty.
    let mut dirty: RECT = std::mem::zeroed();
    let clip_kind = GetClipBox(hdc, &mut dirty);
    let center_dirty = clip_kind == 0
        || (dirty.left < l.video.right
            && dirty.right > l.video.left
            && dirty.top < l.video.bottom
            && dirty.bottom > l.video.top);
    if center_dirty {
        if !v.active {
            draw_empty(hdc, l, v, &f, &p);
        } else if !v.video_visible {
            if v.audio_only {
                draw_audio(hdc, l, v, &f, &p);
            } else {
                draw_pending(hdc, l, v, &f, &p);
            }
        }
    }
    if !l.footer_visible {
        if saved != 0 {
            RestoreDC(hdc, saved);
        }
        f.release();
        return;
    }
    text(
        hdc,
        l.time_elapsed,
        &timestamp(v.time),
        f.mono,
        if v.seeking { p.emphasis } else { p.text },
        DT_RIGHT,
    );
    let total = if v.duration > 0 {
        timestamp(v.duration)
    } else {
        "--:--".into()
    };
    text(hdc, l.time_total, &total, f.mono, p.muted, DT_LEFT);
    // Native controls paint their own surfaces. Do not draw duplicate buttons or sliders here.
    let sep = (l.open.right + l.prev.left) / 2;
    if sep > l.open.right && sep < l.prev.left {
        fill(
            hdc,
            rect(sep, l.open.top + 7, sep + 1, l.open.bottom - 7),
            p.line,
        );
    }
    // Status remains readable during loading/errors without reserving any video.
    if width(l.status) >= 90 {
        let rate = if v.rate.is_finite() && v.rate > 0. {
            v.rate
        } else {
            1.
        };
        let label = if v.seeking {
            format!("Seek to {}", timestamp(v.time))
        } else if (rate - 1.).abs() > 0.001 {
            format!("{}  |  {:.2}x", v.status, rate)
        } else {
            v.status.to_string()
        };
        text(
            hdc,
            l.status,
            &label,
            f.small,
            if v.seeking { p.emphasis } else { p.muted },
            DT_CENTER,
        );
    }
    if width(l.volume_value) >= 30 {
        text(
            hdc,
            l.volume_value,
            &format!("{}%", v.volume.clamp(0, 100)),
            f.volume,
            if v.muted { p.muted } else { p.text },
            DT_LEFT,
        );
    }
    if saved != 0 {
        RestoreDC(hdc, saved);
    }
    f.release();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordinary_and_fullscreen_are_video_first() {
        for (w, h) in [
            (744, 450),
            (900, 600),
            (1164, 650),
            (1280, 720),
            (1920, 1080),
            (480, 320),
            (320, 240),
        ] {
            let l = layout(w, h);
            assert_eq!(
                (l.video.left, l.video.top, l.video.right, l.video.bottom),
                (0, 0, w, h - 64)
            );
            assert_eq!(l.footer.top, l.video.bottom);
            assert_eq!(height(l.footer), 64);
            assert!(l.seek.left < l.seek.right);
            assert!(l.seek.bottom <= l.open.top);
            if w >= 600 {
                assert_eq!(width(l.open), 32);
                assert_eq!(height(l.open), 32);
                assert_eq!(height(l.seek), 23);
            }
            assert!(l.next.right <= l.mute.left, "{w}: transport overlap");
            assert!(l.mute.right <= l.volume.left && l.volume.right <= l.fullscreen.left);
            assert!(l.fullscreen.right <= l.settings.left);
        }
    }
    #[test]
    fn transient_tiny_windows_never_place_native_controls_outside_client() {
        for w in 0..=440 {
            for h in [0, 1, 20, 48, 64, 80, 100, 120, 180, 450] {
                let l = layout_mode(w, h, true, true);
                let controls = [
                    l.open,
                    l.prev,
                    l.play_pause,
                    l.stop,
                    l.next,
                    l.mute,
                    l.fullscreen,
                    l.settings,
                    l.seek,
                    l.volume,
                ];
                for (i, r) in controls.iter().enumerate() {
                    if width(*r) == 0 || height(*r) == 0 {
                        continue;
                    }
                    assert!(
                        r.left >= 0 && r.top >= l.video.bottom && r.right <= w && r.bottom <= h,
                        "native control {i} out of client {w}x{h}: ({},{},{},{})",
                        r.left,
                        r.top,
                        r.right,
                        r.bottom
                    );
                    for q in &controls[..i] {
                        if width(*q) == 0 || height(*q) == 0 {
                            continue;
                        }
                        assert!(
                            r.right <= q.left
                                || r.left >= q.right
                                || r.bottom <= q.top
                                || r.top >= q.bottom,
                            "native controls overlap in transient {w}x{h}"
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn every_native_control_is_contained_in_footer() {
        for (w, h) in [(744, 450), (900, 600), (1920, 1080), (320, 240)] {
            let l = layout(w, h);
            let controls = [
                l.open,
                l.prev,
                l.play_pause,
                l.stop,
                l.next,
                l.mute,
                l.fullscreen,
                l.settings,
                l.seek,
                l.volume,
            ];
            for (i, r) in controls.iter().enumerate() {
                assert!(r.left >= 0 && r.right <= w && r.top >= l.video.bottom && r.bottom <= h);
                for q in &controls[..i] {
                    assert!(
                        r.right <= q.left
                            || r.left >= q.right
                            || r.bottom <= q.top
                            || r.top >= q.bottom,
                        "native child bounds overlap"
                    );
                }
            }
        }
    }
    #[test]
    fn volume_group_is_tight_and_readable_even_at_compact_width() {
        for (w, h) in [(744, 450), (900, 600), (1164, 650), (480, 320), (320, 240)] {
            let l = layout(w, h);
            assert_eq!(l.volume.left - l.mute.right, 2);
            assert_eq!(l.volume_value.left - l.volume.right, 1);
            assert_eq!(width(l.volume_value), 36);
            assert!(width(l.volume) >= 48);
            assert_eq!(
                l.fullscreen.left - l.volume_value.right,
                if w >= 600 { 10 } else { 6 }
            );
            assert_eq!(center(l.volume).1, center(l.volume_value).1);
            assert_eq!(center(l.mute).1, center(l.volume).1);
            assert!(l.next.right < l.mute.left);
            assert!(l.status.right <= l.mute.left || width(l.status) == 0);
        }
        // Verify that the real Windows font fits all values, not just the
        // common two-digit case. This exercises the 100% worst case on GDI.
        unsafe {
            use windows_sys::Win32::Foundation::SIZE;
            let dc = CreateCompatibleDC(0);
            assert_ne!(dc, 0);
            let f = Fonts::new();
            assert_ne!(f.volume, 0);
            let old = SelectObject(dc, f.volume);
            for n in 0..=100 {
                let s: Vec<u16> = format!("{n}%").encode_utf16().collect();
                let mut size = SIZE { cx: 0, cy: 0 };
                assert_ne!(
                    GetTextExtentPoint32W(dc, s.as_ptr(), s.len() as i32, &mut size),
                    0
                );
                assert!(
                    size.cx + 2 <= width(layout(320, 240).volume_value),
                    "{n}% clipped"
                );
                assert!(size.cy <= height(layout(320, 240).volume_value));
            }
            SelectObject(dc, old);
            f.release();
            assert_ne!(DeleteDC(dc), 0);
        }
    }
    #[test]
    fn hidden_footer_and_compact_mode_are_video_first() {
        for (w, h) in [(744, 450), (900, 600), (1164, 650), (420, 180), (420, 160)] {
            let hidden = layout_mode(w, h, false, w <= 420);
            assert!(!hidden.footer_visible);
            assert_eq!(
                (
                    hidden.video.left,
                    hidden.video.top,
                    hidden.video.right,
                    hidden.video.bottom
                ),
                (0, 0, w, h)
            );
            assert_eq!(height(hidden.footer), 0);
            for r in [
                hidden.open,
                hidden.prev,
                hidden.play_pause,
                hidden.stop,
                hidden.next,
                hidden.mute,
                hidden.fullscreen,
                hidden.settings,
                hidden.seek,
                hidden.volume,
            ] {
                assert_eq!(width(r), 0);
                assert_eq!(height(r), 0);
            }
            let l = layout_mode(w, h, true, w <= 420);
            assert!(l.footer_visible);
            assert_eq!(height(l.footer), 64);
            assert_eq!(l.video.bottom, h - 64);
            let controls = [
                l.open,
                l.prev,
                l.play_pause,
                l.stop,
                l.next,
                l.mute,
                l.fullscreen,
                l.settings,
                l.seek,
                l.volume,
            ];
            for (i, r) in controls.iter().enumerate() {
                assert!(r.left >= 0 && r.right <= w && r.top >= l.video.bottom && r.bottom <= h);
                for q in &controls[..i] {
                    assert!(
                        r.right <= q.left
                            || r.left >= q.right
                            || r.bottom <= q.top
                            || r.top >= q.bottom
                    );
                }
            }
        }
        let mini = layout_mode(420, 180, true, true);
        let a = audio_layout(mini.video, true);
        assert_eq!(width(a.cover), 72);
        assert!(a.cover.right < a.info.left && a.info.right <= mini.video.right);
        assert!(a.cover.bottom <= mini.video.bottom && a.info.bottom <= mini.video.bottom);
    }
    #[test]
    fn time_formats() {
        assert_eq!(timestamp(-1), "00:00");
        assert_eq!(timestamp(135_999), "02:15");
        assert_eq!(timestamp(4_000_000), "01:06:40");
    }
    #[test]
    fn audio_layout_and_aspect_are_bounded() {
        for (w, h) in [
            (744, 386),
            (900, 536),
            (1164, 586),
            (1920, 1016),
            (480, 256),
            (320, 176),
            (160, 80),
        ] {
            let r = rect(0, 0, w, h);
            let a = audio_layout(r, false);
            for b in [a.cover, a.info] {
                assert!(
                    b.left >= r.left
                        && b.top >= r.top
                        && b.right <= r.right
                        && b.bottom <= r.bottom
                );
                assert!(b.right >= b.left && b.bottom >= b.top);
            }
            if width(a.cover) > 0 {
                assert_eq!(width(a.cover), height(a.cover));
                assert!(matches!(width(a.cover), 96 | 112));
                assert!(a.wide && a.cover.right < a.info.left);
                let fit = fit_cover(a.cover, 4, 2);
                assert_eq!(width(fit), width(a.cover));
                assert!((height(fit) * 2 - width(fit)).abs() <= 1);
                assert!(fit.top >= a.cover.top && fit.bottom <= a.cover.bottom);
            }
        }
        let p = fit_cover(rect(10, 10, 110, 110), 1, 2);
        assert_eq!((p.left, p.top, p.right, p.bottom), (35, 10, 85, 110));
    }
    #[test]
    fn parent_gdi_black_video_compact_audio_and_native_control_backing() {
        unsafe {
            let original = theme::current();
            theme::set(theme::Theme::dark());
            let p = theme::current().palette();
            let l = layout(900, 600);
            let dc = CreateCompatibleDC(0);
            assert_ne!(dc, 0);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = 900;
            info.bmiHeader.biHeight = -600;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, 0, 0);
            assert_ne!(bmp, 0);
            let old = SelectObject(dc, bmp);
            let old_font = GetCurrentObject(dc, OBJ_FONT as u32);
            let v = View {
                title: "Local file",
                artist: "Prism QA Artist",
                album: "Prism QA Album",
                format: "WAV | PCM",
                artwork: None,
                seeking: false,
                audio_only: false,
                status: "Paused",
                playing: false,
                active: true,
                video_visible: true,
                time: 30_000,
                duration: 60_000,
                volume: 40,
                muted: false,
                rate: 1.0,
            };
            paint(dc, &l, &v);
            for (x, y) in [
                (5, 5),
                (450, 300),
                (890, 200),
                (5, l.footer.top - 1),
                (890, l.footer.top - 1),
            ] {
                assert_eq!(GetPixel(dc, x, y), BLACK);
            }
            assert_eq!(GetPixel(dc, 5, l.footer.bottom - 2), p.chrome);
            assert_eq!(GetPixel(dc, 5, l.footer.top), p.line);
            let sy = center(l.seek).1;
            // The real child seek/volume/button HWNDs own their rendering.
            assert_eq!(GetPixel(dc, l.seek.left + 25, sy), p.chrome);
            assert_eq!(GetPixel(dc, l.seek.right - 25, sy), p.chrome);
            for control in [
                l.open,
                l.prev,
                l.play_pause,
                l.stop,
                l.next,
                l.mute,
                l.volume,
                l.fullscreen,
                l.settings,
            ] {
                let (x, y) = center(control);
                assert_eq!(GetPixel(dc, x, y), p.chrome);
            }
            // Geometry-only art fixture: four opaque BGRA blocks, no media/audio content.
            let mut pixels = vec![];
            for y in 0..4 {
                for x in 0..4 {
                    pixels.extend_from_slice(match (x < 2, y < 2) {
                        (true, true) => &[0, 0, 255, 255],
                        (false, true) => &[0, 255, 0, 255],
                        (true, false) => &[255, 0, 0, 255],
                        (false, false) => &[255, 255, 255, 255],
                    });
                }
            }
            let art = Artwork {
                width: 4,
                height: 4,
                pixels,
            };
            let pending = View {
                video_visible: false,
                artwork: Some(&art),
                status: "Opening media",
                ..v
            };
            paint(dc, &l, &pending);
            let cover = audio_layout(l.video, false).cover;
            assert_eq!(GetPixel(dc, cover.left + 7, cover.top + 7), BLACK);
            let audio = View {
                audio_only: true,
                artwork: None,
                status: "Paused",
                ..pending
            };
            paint(dc, &l, &audio);
            assert_eq!(GetPixel(dc, cover.left + 7, cover.top + 7), p.cover_bg);
            let with_art = View {
                artwork: Some(&art),
                ..audio
            };
            paint(dc, &l, &with_art);
            let qx = width(cover) / 4;
            let qy = height(cover) / 4;
            assert_eq!(GetPixel(dc, cover.left, cover.top), p.line);
            assert_eq!(
                GetPixel(dc, cover.left + qx, cover.top + qy),
                rgb(255, 0, 0)
            );
            assert_eq!(
                GetPixel(dc, cover.right - qx, cover.top + qy),
                rgb(0, 255, 0)
            );
            assert_eq!(
                GetPixel(dc, cover.left + qx, cover.bottom - qy),
                rgb(0, 0, 255)
            );
            assert_eq!(
                GetPixel(dc, cover.right - qx, cover.bottom - qy),
                rgb(255, 255, 255)
            );
            let bad = Artwork {
                width: 4,
                height: 4,
                pixels: vec![0; 9],
            };
            let bad_art = View {
                artwork: Some(&bad),
                ..with_art
            };
            paint(dc, &l, &bad_art);
            assert_eq!(GetPixel(dc, cover.left + 7, cover.top + 7), p.cover_bg);
            let seeking = View {
                time: 45_000,
                seeking: true,
                ..bad_art
            };
            paint(dc, &l, &seeking);
            assert_eq!(
                GetPixel(dc, l.seek.left + width(l.seek) * 2 / 3, sy),
                p.chrome
            );
            let empty = View {
                active: false,
                video_visible: false,
                audio_only: false,
                artwork: None,
                title: "",
                status: "Ready",
                ..seeking
            };
            paint(dc, &l, &empty);
            assert_eq!(GetPixel(dc, 2, 2), BLACK);
            // The real theme changes parent scene/chrome, but actual video
            // stays black even after hiding the entire footer.
            theme::set(theme::Theme::light());
            let light = theme::current().palette();
            paint(dc, &l, &empty);
            assert_eq!(GetPixel(dc, 5, 5), light.scene);
            assert_eq!(GetPixel(dc, 5, l.footer.bottom - 2), light.chrome);
            let video = View {
                active: true,
                video_visible: true,
                ..empty
            };
            paint(dc, &l, &video);
            assert_eq!(GetPixel(dc, 5, 5), BLACK);
            let hidden = layout_mode(900, 600, false, false);
            paint(dc, &hidden, &video);
            assert_eq!(GetPixel(dc, 5, 599), BLACK);
            let mini = layout_mode(420, 180, true, true);
            let song = View {
                audio_only: true,
                video_visible: false,
                artwork: Some(&art),
                title: "Synthetic metadata",
                ..video
            };
            paint(dc, &mini, &song);
            let small = audio_layout(mini.video, true).cover;
            assert_eq!(width(small), 72);
            assert_eq!(
                GetPixel(dc, small.left + 18, small.top + 18),
                rgb(255, 0, 0)
            );
            assert_eq!(GetPixel(dc, 5, 5), light.scene);
            theme::set(original);
            assert_eq!(GetCurrentObject(dc, OBJ_FONT as u32), old_font);
            SelectObject(dc, old);
            assert_ne!(DeleteObject(bmp), 0);
            assert_ne!(DeleteDC(dc), 0);
        }
    }
    #[test]
    fn degenerate_window_does_not_invert_video() {
        for (w, h) in [(0, 0), (1, 1), (10, 15), (320, 140)] {
            let l = layout(w, h);
            assert!(l.video.right >= l.video.left);
            assert!(l.video.bottom >= l.video.top);
        }
    }
}

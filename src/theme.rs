//! Data-only color presets for the native player. Theme state belongs to the
//! Win32 UI thread; child paint callbacks never need to borrow the application.
use std::cell::Cell;
use windows_sys::Win32::{
    Foundation::{COLORREF, HWND},
    UI::{Controls::Dialogs::*, WindowsAndMessaging::IsWindow},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub mode: Mode,
    /// Native COLORREF: 0x00BBGGRR (no alpha or arbitrary style data).
    pub accent: u32,
}

pub const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | ((g as u32) << 8) | ((b as u32) << 16)
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

impl Theme {
    pub const fn dark() -> Self {
        Self {
            mode: Mode::Dark,
            accent: rgb(133, 186, 213),
        }
    }

    pub const fn light() -> Self {
        Self {
            mode: Mode::Light,
            accent: rgb(45, 115, 171),
        }
    }

    pub(crate) fn palette(self) -> Palette {
        let accent = self.accent & 0x00ff_ffff;
        let mut p = match self.mode {
            Mode::Dark => Palette {
                scene: rgb(0, 0, 0),
                chrome: rgb(37, 39, 41),
                line: rgb(59, 61, 65),
                text: rgb(226, 228, 230),
                muted: rgb(174, 178, 183),
                dim: rgb(132, 137, 142),
                cover_bg: rgb(22, 23, 25),
                cover_ring: rgb(80, 83, 87),
                cover_inner_ring: rgb(53, 56, 60),
                button: rgb(46, 48, 51),
                pressed: rgb(27, 29, 31),
                hover: rgb(60, 63, 66),
                hover_border: rgb(103, 108, 113),
                disabled: rgb(105, 107, 111),
                channel: rgb(74, 76, 80),
                thumb: rgb(198, 202, 207),
                thumb_disabled: rgb(92, 94, 98),
                accent,
                emphasis: accent,
                rail_needs_edge: false,
            },
            Mode::Light => Palette {
                scene: rgb(245, 246, 248),
                chrome: rgb(233, 235, 238),
                line: rgb(188, 193, 199),
                text: rgb(35, 38, 42),
                muted: rgb(78, 82, 88),
                dim: rgb(100, 105, 112),
                cover_bg: rgb(226, 229, 233),
                cover_ring: rgb(132, 139, 148),
                cover_inner_ring: rgb(161, 167, 174),
                button: rgb(246, 247, 249),
                pressed: rgb(202, 213, 221),
                hover: rgb(218, 227, 234),
                hover_border: rgb(137, 146, 155),
                disabled: rgb(150, 155, 161),
                channel: rgb(189, 195, 201),
                thumb: rgb(91, 99, 108),
                thumb_disabled: rgb(160, 165, 171),
                accent,
                emphasis: accent,
                rail_needs_edge: false,
            },
        };
        // Preserve the actual user-selected rail fill. When it cannot contrast
        // with chrome/channel, keep focus, status text and a slim rail edge
        // legible using the actual preset's neutral text color.
        if contrast(accent, p.chrome) < 4.5 || contrast(accent, p.scene) < 4.5 {
            p.emphasis = p.text;
        }
        p.rail_needs_edge = contrast(accent, p.channel) < 1.65;
        p
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Palette {
    pub scene: COLORREF,
    pub chrome: COLORREF,
    pub line: COLORREF,
    pub text: COLORREF,
    pub muted: COLORREF,
    pub dim: COLORREF,
    pub cover_bg: COLORREF,
    pub cover_ring: COLORREF,
    pub cover_inner_ring: COLORREF,
    pub button: COLORREF,
    pub pressed: COLORREF,
    pub hover: COLORREF,
    pub hover_border: COLORREF,
    pub disabled: COLORREF,
    pub channel: COLORREF,
    pub thumb: COLORREF,
    pub thumb_disabled: COLORREF,
    pub accent: COLORREF,
    pub emphasis: COLORREF,
    pub rail_needs_edge: bool,
}

fn contrast(a: COLORREF, b: COLORREF) -> f64 {
    fn luminance(c: COLORREF) -> f64 {
        let channel = |shift: u32| {
            let v = ((c >> shift) & 255u32) as f64 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(0) + 0.7152 * channel(8) + 0.0722 * channel(16)
    }
    let a = luminance(a);
    let b = luminance(b);
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

thread_local! {
    static CURRENT: Cell<Theme> = const { Cell::new(Theme::dark()) };
}

/// Called by the owner UI thread after an explicit theme change (or settings load).
pub fn set(mut t: Theme) {
    t.accent &= 0x00ff_ffff;
    CURRENT.with(|state| state.set(t));
}

/// Both parent paint and its actual child notifications read the same UI-thread data.
pub fn current() -> Theme {
    CURRENT.with(Cell::get)
}

/// Show the real, owner-modal Windows RGB color chooser. No files or network
/// requests are made, and cancel leaves the caller's theme unchanged.
pub fn choose_accent(hwnd: HWND, initial: u32) -> Option<u32> {
    unsafe {
        if hwnd == 0 || IsWindow(hwnd) == 0 {
            return None;
        }
        let mut custom = [rgb(255, 255, 255); 16];
        custom[0] = initial & 0x00ff_ffff;
        let mut cc: CHOOSECOLORW = std::mem::zeroed();
        cc.lStructSize = std::mem::size_of::<CHOOSECOLORW>() as u32;
        cc.hwndOwner = hwnd;
        cc.rgbResult = initial & 0x00ff_ffff;
        cc.lpCustColors = custom.as_mut_ptr();
        cc.Flags = CC_RGBINIT | CC_FULLOPEN | CC_ANYCOLOR;
        if ChooseColorW(&mut cc) != 0 {
            Some(cc.rgbResult & 0x00ff_ffff)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_data_only_theme_and_thread_local_default() {
        let original = current();
        let t = Theme {
            mode: Mode::Light,
            accent: 0xff22_44a0,
        };
        set(t);
        assert_eq!(current().mode, Mode::Light);
        assert_eq!(current().accent, 0x22_44a0);
        assert_eq!(std::thread::spawn(current).join().unwrap(), Theme::dark());
        set(original);
        assert_eq!(choose_accent(0, 0), None);
    }
    #[test]
    fn presets_and_arbitrary_accent_keep_focus_legible() {
        let d = Theme::dark().palette();
        let l = Theme::light().palette();
        assert_ne!(d.chrome, l.chrome);
        assert_ne!(d.scene, l.scene);
        assert_ne!(d.text, l.text);
        for p in [d, l] {
            assert!(contrast(p.text, p.chrome) >= 4.5);
            assert!(contrast(p.muted, p.chrome) >= 4.5);
            assert!(contrast(p.emphasis, p.chrome) >= 4.5);
        }
        let chosen = rgb(74, 76, 80);
        let p = Theme {
            mode: Mode::Dark,
            accent: chosen,
        }
        .palette();
        assert_eq!(p.accent, chosen);
        assert!(p.rail_needs_edge);
        assert_eq!(p.emphasis, p.text);
    }
}

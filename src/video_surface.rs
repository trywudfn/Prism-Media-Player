//! Native matte surrounding the embedded VLC rendering child. A STATIC
//! SS_BLACKRECT is *not* an absolute black surface: Windows fills it using the
//! active system window-frame color, which can be gray in custom themes.
//! The host deliberately paints RGB(0,0,0) and leaves the decoder's own child
//! windows alone. No effect on the library's aspect/crop/zoom policy.
use std::{ptr::null, sync::OnceLock};
use windows_sys::Win32::{
    Foundation::{GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::*,
};

const CLASS: &str = "PrismVideoMatte";
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

unsafe fn paint_black(hwnd: HWND, dc: HDC) {
    if dc == 0 {
        return;
    }
    let mut r: RECT = std::mem::zeroed();
    if GetClientRect(hwnd, &mut r) != 0 && r.right > r.left && r.bottom > r.top {
        // This stock brush is always pure black, independent of system
        // colors. Do not select or destroy it. FillRect respects the DC's
        // visible/update clipping, including our WS_CLIPCHILDREN region.
        let brush = GetStockObject(BLACK_BRUSH) as HBRUSH;
        if brush != 0 {
            FillRect(dc, &r, brush);
        }
    }
}

unsafe extern "system" fn matte_wnd(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => {
            paint_black(hwnd, wp as HDC);
            1
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            paint_black(hwnd, dc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_PRINTCLIENT => {
            // Print the host's matte only; never claim it captures VLC pixels.
            paint_black(hwnd, wp as HDC);
            0
        }
        WM_NCHITTEST => {
            // Preserve the passive background behavior of the old STATIC.
            // The main player still receives pointer gestures over the matte.
            HTTRANSPARENT as LRESULT
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn register(instance: HINSTANCE) -> Result<(), String> {
    static REGISTRATION: OnceLock<Result<(), u32>> = OnceLock::new();
    let result = REGISTRATION.get_or_init(|| unsafe {
        let class = wide(CLASS);
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.style = CS_HREDRAW | CS_VREDRAW;
        wc.lpfnWndProc = Some(matte_wnd);
        wc.hInstance = instance;
        wc.hCursor = LoadCursorW(0, IDC_ARROW);
        wc.hbrBackground = GetStockObject(BLACK_BRUSH) as HBRUSH;
        wc.lpszClassName = class.as_ptr();
        if RegisterClassExW(&wc) == 0 {
            Err(GetLastError())
        } else {
            Ok(())
        }
    });
    result.map_err(|code| format!("Could not register the native video matte ({code})."))
}

pub unsafe fn create(parent: HWND, instance: HINSTANCE) -> Result<HWND, String> {
    register(instance)?;
    let class = wide(CLASS);
    let host = CreateWindowExW(
        0,
        class.as_ptr(),
        null(),
        // Our matte must not paint over VLC's embedded video window.
        WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
        0,
        0,
        1,
        1,
        parent,
        0,
        instance,
        null(),
    );
    if host == 0 {
        Err("Could not create media surface.".into())
    } else {
        Ok(host)
    }
}

/// Invalidate exactly this host; never send a forced erase to the renderer
/// child. No timer-based matte repaint, no extra bitmap, no paint-time heap.
unsafe fn invalidate_matte(host: HWND) {
    RedrawWindow(host, null(), 0, RDW_INVALIDATE | RDW_ERASE | RDW_NOCHILDREN);
}

/// Fit the native host to the complete playback rectangle. The embedded VLC
/// renderer itself decides the aspect fit, crop, and zoom inside that host.
/// Explicit invalidation also catches newly exposed strips after a resize.
pub unsafe fn resize(host: HWND, area: RECT) {
    if host == 0 {
        return;
    }
    let width = (area.right - area.left).max(1);
    let height = (area.bottom - area.top).max(1);
    let mut old: RECT = std::mem::zeroed();
    let parent = GetParent(host);
    if parent != 0 && GetWindowRect(host, &mut old) != 0 {
        let mut p = POINT {
            x: old.left,
            y: old.top,
        };
        if ScreenToClient(parent, &mut p) != 0
            && p.x == area.left
            && p.y == area.top
            && old.right - old.left == width
            && old.bottom - old.top == height
        {
            return;
        }
    }
    if SetWindowPos(
        host,
        0,
        area.left,
        area.top,
        width,
        height,
        SWP_NOZORDER | SWP_NOACTIVATE,
    ) != 0
    {
        invalidate_matte(host);
    }
}

pub unsafe fn set_visible(host: HWND, visible: bool) {
    if host == 0 {
        return;
    }
    ShowWindow(host, if visible { SW_SHOWNA } else { SW_HIDE });
    if visible {
        invalidate_matte(host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

    #[test]
    fn native_matte_is_black_and_respects_decoder_clip() {
        unsafe {
            let instance = GetModuleHandleW(null());
            let parent = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                -20000,
                -20000,
                640,
                480,
                0,
                0,
                instance,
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
            let _guard = Parent(parent);
            let host = create(parent, instance).expect("native matte");
            let mut class = [0u16; 64];
            let n = GetClassNameW(host, class.as_mut_ptr(), class.len() as i32);
            assert_eq!(String::from_utf16_lossy(&class[..n as usize]), CLASS);
            let style = GetWindowLongPtrW(host, GWL_STYLE) as u32;
            assert_eq!(
                style & (WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS),
                WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            );
            assert_eq!(
                GetClassLongPtrW(host, GCLP_HBRBACKGROUND) as HBRUSH,
                GetStockObject(BLACK_BRUSH) as HBRUSH,
            );
            let area = RECT {
                left: 8,
                top: 11,
                right: 408,
                bottom: 251,
            };
            resize(host, area);
            let mut client: RECT = std::mem::zeroed();
            assert_ne!(GetClientRect(host, &mut client), 0);
            assert_eq!((client.right, client.bottom), (400, 240));
            let mut actual: RECT = std::mem::zeroed();
            assert_ne!(GetWindowRect(host, &mut actual), 0);
            let mut point = POINT {
                x: actual.left,
                y: actual.top,
            };
            assert_ne!(ScreenToClient(parent, &mut point), 0);
            assert_eq!((point.x, point.y), (8, 11));

            // Capture the actual host's paint message into a native DIB.
            // White/gray sentinel pixels represent stale theme matte content,
            // not any real media. Leave an explicit decoder-shaped clip
            // excluded to prove that our painter respects clipping.
            let dc = CreateCompatibleDC(0);
            assert_ne!(dc, 0);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = 400;
            info.bmiHeader.biHeight = -240;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            let mut bits = null_mut();
            let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, 0, 0);
            assert_ne!(bmp, 0);
            let old = SelectObject(dc, bmp);
            let sentinel = 0x00808080;
            let br = CreateSolidBrush(sentinel);
            assert_ne!(br, 0);
            FillRect(dc, &client, br);
            assert_eq!(SendMessageW(host, WM_ERASEBKGND, dc as WPARAM, 0), 1);
            for (x, y) in [(0, 0), (2, 120), (397, 120), (399, 239)] {
                assert_eq!(GetPixel(dc, x, y), 0);
            }
            FillRect(dc, &client, br);
            let saved = SaveDC(dc);
            assert_ne!(saved, 0);
            ExcludeClipRect(dc, 150, 0, 250, 240);
            SendMessageW(host, WM_PRINTCLIENT, dc as WPARAM, PRF_CLIENT as LPARAM);
            RestoreDC(dc, saved);
            assert_eq!(GetPixel(dc, 1, 120), 0);
            assert_eq!(GetPixel(dc, 398, 120), 0);
            assert_eq!(
                GetPixel(dc, 200, 120),
                sentinel,
                "matte must not overpaint excluded decoder region"
            );

            // Resize to a different aspect and repaint both outside strips.
            let smaller = RECT {
                left: 3,
                top: 4,
                right: 243,
                bottom: 204,
            };
            resize(host, smaller);
            assert_ne!(GetClientRect(host, &mut client), 0);
            assert_eq!((client.right, client.bottom), (240, 200));
            FillRect(dc, &client, br);
            SendMessageW(host, WM_PRINTCLIENT, dc as WPARAM, PRF_CLIENT as LPARAM);
            assert_eq!(GetPixel(dc, 1, 100), 0);
            assert_eq!(GetPixel(dc, 238, 100), 0);

            DeleteObject(br);
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
        }
    }
}

//! The windows of other programs and a picture of the screen (Windows).

#[cfg(not(windows))]
mod os {
    use image::RgbaImage;

    pub fn is_ours(_: usize) -> bool {
        false
    }
    pub fn alive(_: usize) -> bool {
        false
    }
    pub fn switch_to(_: usize) {}
    pub fn capture() -> Option<RgbaImage> {
        None
    }
}

#[cfg(windows)]
mod os {
    use image::RgbaImage;
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
        ReleaseDC, SelectObject, SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER,
        BI_RGB, DIB_RGB_COLORS, HALFTONE, SRCCOPY,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
        SetForegroundWindow, ShowWindowAsync, SM_CXSCREEN, SM_CYSCREEN, SW_RESTORE,
    };

    pub fn is_ours(window: usize) -> bool {
        let mut process = 0;
        // SAFETY: a stale handle leaves `process` at zero.
        unsafe { GetWindowThreadProcessId(window as *mut c_void, &mut process) };
        // SAFETY: only returns a number.
        process == unsafe { GetCurrentProcessId() }
    }

    pub fn alive(window: usize) -> bool {
        let window = window as *mut c_void;
        // SAFETY: both only look the handle up.
        !window.is_null() && unsafe { IsWindow(window) != 0 && IsWindowVisible(window) != 0 }
    }

    /// Gives the screen to another program's window; we must be the one in front.
    pub fn switch_to(window: usize) {
        let window = window as *mut c_void;
        // SAFETY: stale handles make the calls fail.
        unsafe {
            if IsIconic(window) != 0 {
                ShowWindowAsync(window, SW_RESTORE);
            }
            SetForegroundWindow(window);
        }
    }

    /// The primary screen at 960 pixels wide; `None` if it cannot be read or is all black
    /// (as exclusive full screen may be).
    pub fn capture() -> Option<RgbaImage> {
        // SAFETY: every object is checked, the buffer holds width × height 32-bit pixels as
        // the header describes, and each object is released once.
        unsafe {
            let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            if sw <= 0 || sh <= 0 {
                return None;
            }
            let (w, h) = (960, (960 * sh / sw).max(1));
            let screen = GetDC(null_mut());
            if screen.is_null() {
                return None;
            }
            let memory = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, w, h);
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            let mut ok = false;
            if !memory.is_null() && !bitmap.is_null() {
                let old = SelectObject(memory, bitmap);
                SetStretchBltMode(memory, HALFTONE);
                let copied = StretchBlt(memory, 0, 0, w, h, screen, 0, 0, sw, sh, SRCCOPY) != 0;
                SelectObject(memory, old);
                let mut info: BITMAPINFO = std::mem::zeroed();
                info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                info.bmiHeader.biWidth = w;
                info.bmiHeader.biHeight = -h; // top row first
                info.bmiHeader.biPlanes = 1;
                info.bmiHeader.biBitCount = 32;
                info.bmiHeader.biCompression = BI_RGB;
                ok = copied
                    && GetDIBits(
                        memory,
                        bitmap,
                        0,
                        h as u32,
                        pixels.as_mut_ptr().cast(),
                        &mut info,
                        DIB_RGB_COLORS,
                    ) == h;
            }
            DeleteObject(bitmap);
            DeleteDC(memory);
            ReleaseDC(null_mut(), screen);
            if !ok || pixels.chunks_exact(4).all(|p| p[..3] == [0, 0, 0]) {
                return None;
            }
            for p in pixels.chunks_exact_mut(4) {
                p.swap(0, 2); // BGR to RGB
                p[3] = 255;
            }
            RgbaImage::from_raw(w as u32, h as u32, pixels)
        }
    }
}

pub use os::{alive, capture, is_ours, switch_to};

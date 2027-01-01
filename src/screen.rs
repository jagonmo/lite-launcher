//! The windows of other programs and a picture of the screen (Windows).

/// Programs that show windows while a game starts but are not the game.
#[cfg_attr(not(windows), allow(dead_code))]
const NOT_GAMES: [&str; 17] = [
    "applicationframehost.exe",
    "consent.exe",
    "eadesktop.exe",
    "ealauncher.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "explorer.exe",
    "galaxyclient.exe",
    "searchhost.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "steam.exe",
    "steamwebhelper.exe",
    "ubisoftconnect.exe",
    "upc.exe",
    "uplaywebcore.exe",
    "xboxpcapp.exe",
];

/// Whether the program at `path` can be the game (an unreadable path counts as one).
#[cfg_attr(not(windows), allow(dead_code))]
fn may_be_game(path: &str) -> bool {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    !NOT_GAMES.iter().any(|n| name.eq_ignore_ascii_case(n))
}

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
    pub fn minimize(_: usize) {}
    pub fn exclusive_running() -> bool {
        false
    }
    pub fn nothing_in_front() -> bool {
        false
    }
    pub fn minimized(_: usize) -> bool {
        false
    }
    pub fn front_game() -> Option<bool> {
        None
    }
    pub fn front_name() -> String {
        String::new()
    }
    pub fn hide_minimized() {}
    pub fn tuck_away() -> Vec<String> {
        Vec::new()
    }
    pub fn capture() -> Option<RgbaImage> {
        None
    }
}

#[cfg(windows)]
mod os {
    use image::RgbaImage;
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{CloseHandle, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
        ReleaseDC, SelectObject, SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER,
        BI_RGB, DIB_RGB_COLORS, HALFTONE, SRCCOPY,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        ArrangeIconicWindows, FindWindowExW, GetClassNameW, GetDesktopWindow, GetForegroundWindow,
        GetShellWindow, GetSystemMetrics, GetWindowPlacement, GetWindowRect,
        GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, SetForegroundWindow,
        SetWindowPlacement, ShowWindowAsync, SystemParametersInfoW, ARW_HIDE, MINIMIZEDMETRICS,
        SM_CXSCREEN, SM_CYSCREEN, SPI_SETMINIMIZEDMETRICS, SW_MINIMIZE, SW_RESTORE,
        SW_SHOWMINNOACTIVE, WINDOWPLACEMENT, WPF_ASYNCWINDOWPLACEMENT, WPF_SETMINPOSITION,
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

    /// Whether a Direct3D program has the screen to itself: nothing can float over it.
    pub fn exclusive_running() -> bool {
        let mut state = 0;
        // SAFETY: only writes the state.
        let result = unsafe { SHQueryUserNotificationState(&mut state) };
        result == 0 && state == QUNS_RUNNING_D3D_FULL_SCREEN
    }

    pub fn minimized(window: usize) -> bool {
        // SAFETY: only looks the handle up.
        alive(window) && unsafe { IsIconic(window as *mut c_void) != 0 }
    }

    /// Whether, with no desktop running, no window is in front to be seen.
    pub fn nothing_in_front() -> bool {
        // SAFETY: these only return handles; stale ones make the checks fail.
        unsafe {
            if !GetShellWindow().is_null() {
                return false;
            }
            let window = GetForegroundWindow();
            !alive(window as usize) || IsIconic(window) != 0
        }
    }

    /// The window in front, if it may be a game: `true` when it covers the whole screen.
    pub fn front_game() -> Option<bool> {
        // SAFETY: only returns a handle.
        let window = unsafe { GetForegroundWindow() };
        if !alive(window as usize) || is_ours(window as usize) {
            return None;
        }
        let mut process = 0;
        // SAFETY: a stale handle leaves `process` at zero.
        unsafe { GetWindowThreadProcessId(window, &mut process) };
        if !super::may_be_game(&program(process)) {
            return None;
        }
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: `r` is a valid rectangle to fill; the metrics are plain numbers.
        unsafe {
            if GetWindowRect(window, &mut r) == 0 {
                return None;
            }
            Some(
                r.left <= 0
                    && r.top <= 0
                    && r.right >= GetSystemMetrics(SM_CXSCREEN)
                    && r.bottom >= GetSystemMetrics(SM_CYSCREEN),
            )
        }
    }

    /// The file name of the program whose window is in front.
    pub fn front_name() -> String {
        let mut process = 0;
        // SAFETY: a null or stale window leaves `process` at zero.
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
        let path = program(process);
        path.rsplit('\\').next().unwrap_or_default().to_string()
    }

    /// Without the desktop there is no taskbar, and Windows leaves a minimized game as a
    /// small title bar over the screen; this keeps those out of sight.
    pub fn hide_minimized() {
        let mut m = MINIMIZEDMETRICS {
            cbSize: std::mem::size_of::<MINIMIZEDMETRICS>() as u32,
            iWidth: 160,
            iHorzGap: 0,
            iVertGap: 0,
            iArrange: ARW_HIDE,
        };
        // SAFETY: the structure has its size set; the change is not saved to the profile.
        unsafe {
            SystemParametersInfoW(
                SPI_SETMINIMIZEDMETRICS,
                m.cbSize,
                (&mut m as *mut MINIMIZEDMETRICS).cast(),
                0,
            );
            ArrangeIconicWindows(GetDesktopWindow());
        }
    }

    /// Moves other programs' minimized windows off the screen, and describes the windows
    /// that were there (for the log).
    pub fn tuck_away() -> Vec<String> {
        let mut seen = Vec::new();
        let mut at = null_mut();
        loop {
            // SAFETY: walks the top-level windows; no pointers are dereferenced.
            at = unsafe { FindWindowExW(null_mut(), at, std::ptr::null(), std::ptr::null()) };
            if at.is_null() {
                return seen;
            }
            if !alive(at as usize) || is_ours(at as usize) {
                continue;
            }
            let mut r = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let mut process = 0;
            let mut class = [0u16; 64];
            // SAFETY: valid buffers of the sizes passed; stale handles make the calls fail.
            let (minimized, len) = unsafe {
                GetWindowRect(at, &mut r);
                GetWindowThreadProcessId(at, &mut process);
                let len = GetClassNameW(at, class.as_mut_ptr(), class.len() as i32);
                (IsIconic(at) != 0, len)
            };
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            // Nothing to see: empty, or already off the screen.
            if w <= 1 || h <= 1 || r.right <= 0 || r.bottom <= 0 {
                continue;
            }
            let moved = match minimized {
                true if move_off_screen(at) => " min, moved",
                true => " min, not moved",
                false => "",
            };
            let path = program(process);
            seen.push(format!(
                "win {} {} {w}x{h}@{},{}{moved}",
                path.rsplit('\\').next().unwrap_or_default(),
                String::from_utf16_lossy(&class[..len.max(0) as usize]),
                r.left,
                r.top,
            ));
        }
    }

    /// Changes where a minimized window sits; fails for programs run as administrator.
    fn move_off_screen(window: *mut c_void) -> bool {
        // SAFETY: the structure has its size set; stale handles make the calls fail.
        unsafe {
            let mut p: WINDOWPLACEMENT = std::mem::zeroed();
            p.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            if GetWindowPlacement(window, &mut p) == 0 {
                return false;
            }
            p.flags |= WPF_SETMINPOSITION | WPF_ASYNCWINDOWPLACEMENT;
            p.showCmd = SW_SHOWMINNOACTIVE as u32;
            p.ptMinPosition.x = -32000;
            p.ptMinPosition.y = -32000;
            SetWindowPlacement(window, &p) != 0
        }
    }

    /// The program file of a process; empty if it cannot be read.
    fn program(process: u32) -> String {
        let mut name = [0u16; 1024];
        let mut len = name.len() as u32;
        // SAFETY: the buffer holds `len` characters, and the handle is closed once.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
            if handle.is_null() {
                return String::new();
            }
            if QueryFullProcessImageNameW(handle, 0, name.as_mut_ptr(), &mut len) == 0 {
                len = 0;
            }
            CloseHandle(handle);
        }
        String::from_utf16_lossy(&name[..len as usize])
    }

    /// Takes a game off the screen without closing it: one in exclusive full screen keeps
    /// the screen, and ours stays black, until it is minimized.
    pub fn minimize(window: usize) {
        if alive(window) {
            // SAFETY: asks without waiting; a stale handle makes the call fail.
            unsafe { ShowWindowAsync(window as *mut c_void, SW_MINIMIZE) };
        }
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

pub use os::{
    alive, capture, exclusive_running, front_game, front_name, hide_minimized, is_ours, minimize,
    minimized, nothing_in_front, switch_to, tuck_away,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_windows_are_not_games() {
        assert!(!may_be_game(
            r"C:\Program Files (x86)\Steam\steamwebhelper.exe"
        ));
        assert!(!may_be_game(r"C:\Windows\Explorer.EXE"));
        assert!(may_be_game(r"D:\Games\Blasphemous\Blasphemous.exe"));
        assert!(may_be_game(""));
    }
}

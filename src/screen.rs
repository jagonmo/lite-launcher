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

    pub fn is_ours(_: usize) -> bool {
        false
    }
    pub fn alive(_: usize) -> bool {
        false
    }
    pub fn switch_to(_: usize) {}
    pub fn close(_: usize) -> bool {
        false
    }
    pub fn kill(_: usize) -> bool {
        false
    }
    pub fn process_of(_: usize) -> Option<u32> {
        None
    }
    pub fn pause(_: u32) -> bool {
        false
    }
    pub fn unpause(_: u32) {}
    pub fn minimize(_: usize) {}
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
    pub fn program_of(_: usize) -> String {
        String::new()
    }
    pub fn hide_minimized() {}
    pub fn keep_steam_behind() {}
    pub fn fill_screen(_: usize) {}
    pub fn tuck_away() -> Vec<String> {
        Vec::new()
    }
}

#[cfg(windows)]
mod os {
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{CloseHandle, RECT};
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SUSPEND_RESUME, PROCESS_TERMINATE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        ArrangeIconicWindows, FindWindowExW, GetClassNameW, GetDesktopWindow, GetForegroundWindow,
        GetShellWindow, GetSystemMetrics, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect,
        GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, PostMessageW,
        SetForegroundWindow, SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, ShowWindowAsync,
        SystemParametersInfoW, ARW_HIDE, GWL_STYLE, HWND_BOTTOM, MINIMIZEDMETRICS, SM_CXSCREEN,
        SM_CYSCREEN, SPI_SETMINIMIZEDMETRICS, SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_MINIMIZE, SW_RESTORE, SW_SHOWMINNOACTIVE,
        WINDOWPLACEMENT, WM_CLOSE, WPF_ASYNCWINDOWPLACEMENT, WPF_SETMINPOSITION, WS_CAPTION,
        WS_THICKFRAME,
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

    /// The program file behind a window; empty if it cannot be read.
    pub fn program_of(window: usize) -> String {
        let mut process = 0;
        // SAFETY: a null or stale window leaves `process` at zero.
        unsafe { GetWindowThreadProcessId(window as *mut c_void, &mut process) };
        program(process)
    }

    /// Takes the frame off another program's window and gives it the whole screen. On a
    /// thread, as the program has to answer. One in exclusive full screen has no frame.
    pub fn fill_screen(window: usize) {
        std::thread::spawn(move || {
            let window = window as *mut c_void;
            // SAFETY: plain numbers and another program's handle; stale ones make them fail.
            let (had_frame, done) = unsafe {
                let style = GetWindowLongPtrW(window, GWL_STYLE);
                let frame = (WS_CAPTION | WS_THICKFRAME) as isize;
                if style & WS_CAPTION as isize != WS_CAPTION as isize {
                    (false, false)
                } else {
                    SetWindowLongPtrW(window, GWL_STYLE, style & !frame);
                    let done = SetWindowPos(
                        window,
                        null_mut(),
                        0,
                        0,
                        GetSystemMetrics(SM_CXSCREEN),
                        GetSystemMetrics(SM_CYSCREEN),
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                    );
                    (true, done != 0)
                }
            };
            if had_frame {
                crate::buttons::note(&format!("game window: frame removed, filled {done}"));
            }
        });
    }

    /// For a while, keeps the windows of Steam behind everything, on a thread of its own: its
    /// "shutting down" notice would otherwise show over the launcher.
    pub fn keep_steam_behind() {
        const FOR: Duration = Duration::from_secs(20);
        const EVERY: Duration = Duration::from_millis(100);
        std::thread::spawn(|| {
            let since = Instant::now();
            while since.elapsed() < FOR {
                let mut at = null_mut();
                loop {
                    // SAFETY: walks the top-level windows; no pointers are dereferenced.
                    at = unsafe {
                        FindWindowExW(null_mut(), at, std::ptr::null(), std::ptr::null())
                    };
                    if at.is_null() {
                        break;
                    }
                    // SAFETY: a stale handle answers no.
                    if unsafe { IsWindowVisible(at) } == 0 {
                        continue;
                    }
                    let path = program_of(at as usize).to_lowercase();
                    if !(path.ends_with(r"\steam.exe") || path.ends_with(r"\steamwebhelper.exe")) {
                        continue;
                    }
                    // SAFETY: only changes the stacking order; stale handles make it fail.
                    unsafe {
                        SetWindowPos(
                            at,
                            HWND_BOTTOM,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                        )
                    };
                }
                std::thread::sleep(EVERY);
            }
        });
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
                true if move_off_screen(at) => "moved ",
                true => "not moved ",
                false => "",
            };
            let path = program(process);
            seen.push(format!(
                "win {moved}{} {} {w}x{h}@{},{}",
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

    /// Asks a window to close without waiting; `false` if the request could not be sent,
    /// as happens with programs run as administrator.
    pub fn close(window: usize) -> bool {
        // SAFETY: posts a message without pointers; a stale handle makes the call fail.
        alive(window) && unsafe { PostMessageW(window as *mut c_void, WM_CLOSE, 0, 0) != 0 }
    }

    /// Ends the process that owns a window.
    pub fn kill(window: usize) -> bool {
        if !alive(window) || is_ours(window) {
            return false;
        }
        let mut process = 0;
        // SAFETY: a stale handle leaves `process` at zero; the process handle is closed once.
        unsafe {
            GetWindowThreadProcessId(window as *mut c_void, &mut process);
            let handle = OpenProcess(PROCESS_TERMINATE, 0, process);
            if handle.is_null() {
                return false;
            }
            let ended = TerminateProcess(handle, 1) != 0;
            CloseHandle(handle);
            ended
        }
    }

    #[link(name = "ntdll", kind = "raw-dylib")]
    extern "system" {
        fn NtSuspendProcess(process: *mut c_void) -> i32;
        fn NtResumeProcess(process: *mut c_void) -> i32;
    }

    /// The process that owns another program's window.
    pub fn process_of(window: usize) -> Option<u32> {
        if !alive(window) || is_ours(window) {
            return None;
        }
        let mut process = 0;
        // SAFETY: a stale handle leaves `process` at zero.
        unsafe { GetWindowThreadProcessId(window as *mut c_void, &mut process) };
        (process != 0).then_some(process)
    }

    fn with_process(process: u32, act: unsafe extern "system" fn(*mut c_void) -> i32) -> bool {
        // SAFETY: the handle is checked, and closed once.
        unsafe {
            let handle = OpenProcess(PROCESS_SUSPEND_RESUME, 0, process);
            if handle.is_null() {
                return false;
            }
            let done = act(handle) >= 0;
            CloseHandle(handle);
            done
        }
    }

    /// Freezes a program until `unpause`. One that protects itself refuses.
    pub fn pause(process: u32) -> bool {
        with_process(process, NtSuspendProcess)
    }

    /// Does nothing to a program that is not paused.
    pub fn unpause(process: u32) {
        with_process(process, NtResumeProcess);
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
}

pub use os::{
    alive, close, fill_screen, front_game, front_name, hide_minimized, is_ours, keep_steam_behind,
    kill, minimize, minimized, nothing_in_front, pause, process_of, program_of, switch_to,
    tuck_away, unpause,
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

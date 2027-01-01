//! The quick panel over a running game: the window shrinks to the panel, stays on top, and
//! goes back behind the game when the panel closes.

use super::*;
use crate::buttons::{self, Press};

pub(super) struct Overlay {
    /// Scale of the whole screen, as the window no longer tells it.
    pub(super) sc: f32,
    /// The window that had the screen.
    game: usize,
    /// The game had the screen to itself and was minimized to make room.
    minimized: bool,
    /// The last input the panel received.
    used: Instant,
    heard_input: bool,
}

/// An untouched panel closes by itself: should its input never arrive (something else holds
/// the controller), the game still comes back.
const IDLE: Duration = Duration::from_secs(15);

/// How the last attempt to show the panel over a game went, for the diagnostics line.
#[derive(Clone, Copy)]
pub(super) struct Attempt {
    pub(super) minimized: bool,
}

/// Where the window goes: a card as wide as the panel at the right of the screen.
/// Returns x, y, width and height for a screen of `sw` × `sh` pixels at scale `sc`.
fn place(sw: u32, sh: u32, sc: f32, panel_w: f32) -> (i32, i32, u32, u32) {
    let gap = (24.0 * sc).round() as u32;
    let w = ((panel_w * sc).round() as u32).min(sw);
    let h = sh.saturating_sub(2 * gap).max(1);
    (sw.saturating_sub(w + gap) as i32, gap as i32, w, h)
}

impl App {
    /// Starts listening for the handheld's extra buttons.
    pub(super) fn listen_buttons(&mut self) {
        if let Some(wake) = self.wake.clone() {
            buttons::spawn(self.button_ch.0.clone(), move || wake());
        }
    }

    pub(super) fn poll_buttons(&mut self) {
        while let Ok(press) = self.button_ch.1.try_recv() {
            if self.booting() {
                continue;
            }
            match press {
                Press::Menu if self.overlay.is_some() => self.close_overlay(true),
                // Ask the system which window is in front: a missed focus event must not
                // open the panel behind the game.
                Press::Menu if os::in_front().unwrap_or(self.focused) => self.toggle_panel(),
                Press::Menu => self.open_overlay(),
                // The ROG button goes to the launcher and, from there, back to the game.
                Press::Home => {
                    if self.overlay.is_some() {
                        self.close_overlay(false);
                    } else if os::in_front().unwrap_or(self.focused) {
                        if self.running_alive() {
                            self.resume_game();
                        } else {
                            self.close_panel();
                        }
                        continue;
                    } else {
                        self.remember_game(os::foreground());
                    }
                    self.show_launcher();
                    self.canvas.window_mut().restore();
                    os::to_front(false);
                }
            }
            self.dirty = true;
        }
        if self
            .overlay
            .as_ref()
            .is_some_and(|o| o.used.elapsed() >= IDLE)
        {
            buttons::note("panel closed by itself: no input");
            self.close_overlay(true);
        }
        // Closed from inside (B, sleep…): give the screen back to the game.
        if self.overlay.is_some() && self.panel.is_none() {
            self.close_overlay(true);
        }
    }

    fn open_overlay(&mut self) {
        let window = self.canvas.window();
        let Ok(screen) = window
            .display_index()
            .and_then(|i| window.subsystem().display_bounds(i))
        else {
            return;
        };
        let (sw, sh) = (screen.width(), screen.height());
        let sc = Lay::new(sw as f32, sh as f32, false).sc;
        let (x, y, w, h) = place(sw, sh, sc, panel::PANEL_W);
        let game = os::foreground();
        self.remember_game(game);
        // Nothing can be drawn over exclusive full screen.
        let exclusive = os::exclusive_full_screen();
        if exclusive {
            os::minimize(game);
        }
        self.overlay = Some(Overlay {
            sc,
            game,
            minimized: exclusive,
            used: Instant::now(),
            heard_input: false,
        });
        // The controller must work even if the system denies the focus.
        sdl2::hint::set("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "1");
        self.focused = true;
        self.unfocused_at = None;
        self.splash = None;
        self.menu = None;
        self.open_panel();
        let window = self.canvas.window_mut();
        let _ = window.set_fullscreen(FullscreenType::Off);
        window.set_bordered(false);
        let _ = window.set_size(w, h);
        window.set_position(
            WindowPos::Positioned(screen.x() + x),
            WindowPos::Positioned(screen.y() + y),
        );
        os::round_corners(Some((w, h, (28.0 * sc).round() as u32)));
        if exclusive {
            os::to_front(true);
        } else {
            // Without taking the focus: the game stays on screen behind the panel.
            os::float_above(true);
        }
        self.overlay_attempt = Some(Attempt {
            minimized: exclusive,
        });
        buttons::note(&format!(
            "panel over window {game:#x}: exclusive={exclusive}"
        ));
    }

    /// `back`: hand the screen to the game again.
    pub(super) fn close_overlay(&mut self, back: bool) {
        let Some(o) = self.overlay.take() else { return };
        buttons::note(&format!("panel closed, back to the game: {back}"));
        sdl2::hint::set("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "0");
        self.close_panel();
        os::float_above(false);
        os::round_corners(None);
        if back && o.minimized {
            os::restore(o.game);
            os::activate(o.game);
        }
        // Behind the game before growing to the whole screen, so it never covers it.
        if back {
            os::behind(o.game);
        }
        let _ = self
            .canvas
            .window_mut()
            .set_fullscreen(FullscreenType::Desktop);
        if back {
            os::behind(o.game);
            self.focused = false;
            self.unfocused_at = Some(Instant::now());
        }
    }

    /// A button, stick or touch reached us.
    pub fn input_seen(&mut self) {
        if let Some(o) = self.overlay.as_mut() {
            o.used = Instant::now();
            if !std::mem::replace(&mut o.heard_input, true) {
                buttons::note("panel received input");
            }
        }
    }

    pub(super) fn overlay_wake(&self) -> Option<Instant> {
        self.overlay.as_ref().map(|o| o.used + IDLE)
    }

    /// Whether the overlay is open. Losing the focus then changes nothing: games often take
    /// it back at once, and closing on that would hide the panel before it is seen.
    pub(super) fn overlay_open(&self) -> bool {
        self.overlay.is_some()
    }
}

#[cfg(windows)]
mod os {
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_MENU};
    use windows_sys::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetForegroundWindow, GetWindowLongPtrW, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
        ShowWindowAsync, GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SWP_SHOWWINDOW, SW_MINIMIZE, SW_RESTORE, SW_SHOWNOACTIVATE, WS_EX_NOACTIVATE,
    };

    /// Our visible window.
    fn ours() -> Option<*mut c_void> {
        let mut at = null_mut();
        loop {
            // SAFETY: walks the top-level windows; no pointers are dereferenced.
            unsafe {
                at = FindWindowExW(null_mut(), at, std::ptr::null(), std::ptr::null());
                if at.is_null() {
                    return None;
                }
                let mut process = 0;
                GetWindowThreadProcessId(at, &mut process);
                if process == GetCurrentProcessId() && IsWindowVisible(at) != 0 {
                    return Some(at);
                }
            }
        }
    }

    /// Cuts the window to a rounded rectangle (width, height, radius), or leaves it whole.
    pub fn round_corners(shape: Option<(u32, u32, u32)>) {
        let Some(window) = ours() else { return };
        // SAFETY: our own window; the system owns the region once it is set.
        unsafe {
            let region = shape.map_or(null_mut(), |(w, h, r)| {
                let (w, h, d) = (w as i32, h as i32, 2 * r as i32);
                CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d)
            });
            SetWindowRgn(window, region, 1);
        }
    }

    fn order(after: *mut c_void) {
        if let Some(window) = ours() {
            // SAFETY: only changes the stacking order; stale handles make the call fail.
            unsafe {
                SetWindowPos(
                    window,
                    after,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                )
            };
        }
    }

    pub fn foreground() -> usize {
        // SAFETY: only returns a handle.
        unsafe { GetForegroundWindow() as usize }
    }

    /// Whether the window in front is one of ours.
    pub fn in_front() -> Option<bool> {
        let mut process = 0;
        // SAFETY: a null or stale window leaves `process` at zero.
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
        // SAFETY: only returns a number.
        Some(process == unsafe { GetCurrentProcessId() })
    }

    /// Keeps our window above the others without ever giving it the focus (so a tap on it
    /// does not take it from the game either), or back to a normal window.
    pub fn float_above(on: bool) {
        if let Some(window) = ours() {
            // SAFETY: changes a style bit of our own window.
            unsafe {
                let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
                let bit = WS_EX_NOACTIVATE as isize;
                let style = if on { style | bit } else { style & !bit };
                SetWindowLongPtrW(window, GWL_EXSTYLE, style);
                if on && IsIconic(window) != 0 {
                    ShowWindow(window, SW_SHOWNOACTIVATE);
                }
            }
        }
        topmost(on);
    }

    /// Puts our window in front, above all others if `stay`. Only calls that return even
    /// when the program in front is not answering.
    pub fn to_front(stay: bool) {
        // Windows only lets the process that had the last input take the foreground.
        claim_foreground();
        topmost(stay);
        if let Some(window) = ours() {
            // SAFETY: our own window.
            unsafe { SetForegroundWindow(window) };
        }
    }

    /// Taps Alt, which counts as input from this process.
    fn claim_foreground() {
        // SAFETY: synthesizes a key press and its release.
        unsafe {
            keybd_event(VK_MENU as u8, 0, 0, 0);
            keybd_event(VK_MENU as u8, 0, KEYEVENTF_KEYUP, 0);
        }
    }

    pub fn exclusive_full_screen() -> bool {
        let mut state = 0;
        // SAFETY: `state` is a local the call writes to.
        let ok = unsafe { SHQueryUserNotificationState(&mut state) } >= 0;
        ok && state == QUNS_RUNNING_D3D_FULL_SCREEN
    }

    fn show(window: usize, how: i32) {
        // SAFETY: stale handles make the call fail.
        unsafe { ShowWindowAsync(window as *mut c_void, how) };
    }

    pub fn minimize(window: usize) {
        show(window, SW_MINIMIZE);
    }

    pub fn restore(window: usize) {
        show(window, SW_RESTORE);
    }

    pub fn topmost(on: bool) {
        order(if on { HWND_TOPMOST } else { HWND_NOTOPMOST });
    }

    pub fn activate(window: usize) {
        // SAFETY: stale handles make the call fail.
        unsafe { SetForegroundWindow(window as *mut c_void) };
    }

    pub fn behind(window: usize) {
        if window != 0 {
            order(window as *mut c_void);
        }
    }
}

#[cfg(not(windows))]
mod os {
    pub fn foreground() -> usize {
        0
    }
    pub fn activate(_: usize) {}
    pub fn in_front() -> Option<bool> {
        None
    }
    pub fn exclusive_full_screen() -> bool {
        false
    }
    pub fn minimize(_: usize) {}
    pub fn to_front(_: bool) {}
    pub fn float_above(_: bool) {}
    pub fn round_corners(_: Option<(u32, u32, u32)>) {}
    pub fn restore(_: usize) {}
    pub fn behind(_: usize) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_sits_at_the_right() {
        assert_eq!(place(1920, 1080, 1.0, 640.0), (1256, 24, 640, 1032));
    }
}

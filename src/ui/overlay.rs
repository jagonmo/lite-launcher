//! The quick panel over a running game: the window shrinks to the panel, stays on top, and
//! goes back behind the game when the panel closes.

use super::*;
use crate::buttons::{self, Press};

/// Focus changes right after opening come from moving the window itself.
const SETTLE: Duration = Duration::from_millis(700);

pub(super) struct Overlay {
    /// Scale of the whole screen, as the window no longer tells it.
    pub(super) sc: f32,
    /// The window that had the screen.
    game: usize,
    since: Instant,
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
                Press::Menu if self.focused => self.toggle_panel(),
                Press::Menu => self.open_overlay(),
                Press::Home => {
                    self.close_overlay(false);
                    self.close_panel();
                    if !self.focused {
                        self.canvas.window_mut().raise();
                    }
                }
            }
            self.dirty = true;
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
        self.overlay = Some(Overlay {
            sc,
            game: os::foreground(),
            since: Instant::now(),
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
        window.show();
        os::topmost(true);
        window.raise();
    }

    /// `back`: hand the screen to the game again.
    pub(super) fn close_overlay(&mut self, back: bool) {
        let Some(o) = self.overlay.take() else { return };
        sdl2::hint::set("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "0");
        self.close_panel();
        os::topmost(false);
        if back {
            os::activate(o.game);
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

    /// Focus lost with the overlay open (the game was touched): put the window away.
    /// Returns whether there is nothing else to do.
    pub(super) fn overlay_focus_lost(&mut self) -> bool {
        match &self.overlay {
            Some(o) if o.since.elapsed() < SETTLE => true,
            Some(_) => {
                self.close_overlay(false);
                false
            }
            None => false,
        }
    }
}

#[cfg(windows)]
mod os {
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible,
        SetForegroundWindow, SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE,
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
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
        }
    }

    pub fn foreground() -> usize {
        // SAFETY: only returns a handle.
        unsafe { GetForegroundWindow() as usize }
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
    pub fn topmost(_: bool) {}
    pub fn activate(_: usize) {}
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

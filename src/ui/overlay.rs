//! The quick panel over a game. It is a window of its own, in a process of its own: on top of
//! everything, never taking the focus and never touching what is behind it. The launcher
//! starts it and ends it; the panel cannot be left stuck, as closing it is ending it.

use std::io::Read;
use std::process::{ChildStdin, Command, Stdio};

use super::*;
use crate::buttons::{self, Press};

/// The flag that starts LiteGame as just the panel.
pub const FLAG: &str = "--overlay";
/// How often the launcher checks on a game while the panel floats over it.
const ADOPT_EVERY: Duration = Duration::from_millis(500);

/// An untouched panel closes by itself: its input may never arrive.
const IDLE: Duration = Duration::from_secs(15);

/// How often the panel puts itself back on top, as a game may claim that place again.
const RAISE: Duration = Duration::from_millis(500);

/// State of the panel process.
pub(super) struct Overlay {
    /// Scale of the whole screen, as the window does not tell it.
    pub(super) sc: f32,
    used: Instant,
    raised: Instant,
}

/// The launcher's hold on a running panel process.
pub(super) struct Child {
    /// Closing this tells the panel to end.
    _stdin: Option<ChildStdin>,
    ended: std::sync::mpsc::Receiver<String>,
}

/// Where the panel goes: a card as wide as the panel at the right of the screen.
/// Returns x, y, width and height for a screen of `sw` × `sh` pixels at scale `sc`.
fn place(sw: u32, sh: u32, sc: f32, panel_w: f32) -> (i32, i32, u32, u32) {
    let gap = (24.0 * sc).round() as u32;
    let w = ((panel_w * sc).round() as u32).min(sw);
    let h = sh.saturating_sub(2 * gap).max(1);
    (sw.saturating_sub(w + gap) as i32, gap as i32, w, h)
}

/// Place, size and scale of the panel window on a screen of `sw` × `sh` pixels.
pub fn window_rect(sw: u32, sh: u32) -> (i32, i32, u32, u32, f32) {
    let sc = Lay::new(sw as f32, sh as f32, false).sc;
    let (x, y, w, h) = place(sw, sh, sc, panel::PANEL_W);
    (x, y, w, h, sc)
}

/// In the panel process: ends it when the launcher closes our input. It works even if the
/// main thread is stuck.
fn end_with_the_launcher() {
    std::thread::spawn(|| {
        let mut buf = [0u8; 16];
        while std::io::stdin().read(&mut buf).is_ok_and(|n| n > 0) {}
        std::process::exit(0);
    });
}

impl App {
    /// Starts listening for the handheld's extra buttons.
    pub(super) fn listen_buttons(&mut self) {
        if let Some(wake) = self.wake.clone() {
            buttons::spawn(self.button_ch.0.clone(), move || wake());
        }
    }

    pub(super) fn poll_buttons(&mut self) {
        if let Some(o) = self.overlay.as_mut() {
            if o.raised.elapsed() >= RAISE {
                o.raised = Instant::now();
                os::raise();
            }
        }
        while let Ok(press) = self.button_ch.1.try_recv() {
            if self.booting() {
                continue;
            }
            // In front but never told so: nothing would be drawn in answer to the button.
            if !self.focused && os::in_front() == Some(true) {
                self.focus_regained();
            }
            buttons::note(&format!(
                "front {}, focused {}, pad presses {}",
                crate::screen::front_name(),
                self.focused,
                self.pad_presses
            ));
            match press {
                Press::Menu if self.child.is_some() => self.close_child(),
                // Ask the system which window is in front: a missed focus event must not
                // open the panel behind the game.
                Press::Menu if os::in_front().unwrap_or(self.focused) => self.toggle_panel(),
                Press::Menu => self.open_child(),
                // The ROG button goes to the launcher and, from there, back to the game.
                Press::Home => {
                    self.close_child();
                    if os::in_front().unwrap_or(self.focused)
                        || self.waiting_to_resume(os::foreground())
                    {
                        if self.running_alive() {
                            self.resume_game();
                        } else {
                            self.close_panel();
                        }
                        continue;
                    }
                    self.remember_game(os::foreground());
                    buttons::note("launcher shown");
                    self.show_launcher();
                    self.minimize_game();
                    self.keep_drawing();
                    self.canvas.window_mut().restore();
                    os::to_front();
                    self.fit_screen();
                    // Windows does not always report the focus after an exclusive full
                    // screen game, and without it nothing is drawn: a black screen.
                    self.focus_regained();
                    buttons::note(&format!("front now: {}", crate::screen::front_name()));
                }
            }
            self.dirty = true;
        }
        self.reap_child();
        self.adopt_panel();
        if self
            .overlay
            .as_ref()
            .is_some_and(|o| o.used.elapsed() >= IDLE)
        {
            buttons::note("panel: closed, no input");
            self.close_panel();
        }
    }

    /// Opens the panel over whatever is on screen.
    fn open_child(&mut self) {
        buttons::note(&format!("front: {}", crate::screen::front_name()));
        self.remember_game(os::foreground());
        let (Ok(exe), Some(wake)) = (std::env::current_exe(), self.wake.clone()) else {
            return;
        };
        let spawned = Command::new(exe).arg(FLAG).stdin(Stdio::piped()).spawn();
        let mut child = match spawned {
            Ok(c) => c,
            Err(e) => return buttons::note(&format!("panel: did not start: {e}")),
        };
        buttons::note("panel: started");
        let stdin = child.stdin.take();
        let (tx, ended) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let end = child
                .wait()
                .map_or_else(|e| e.to_string(), |s| s.to_string());
            let _ = tx.send(end);
            wake();
        });
        self.child = Some(Child {
            _stdin: stdin,
            ended,
        });
    }

    fn close_child(&mut self) {
        if self.child.take().is_some() {
            buttons::note("panel: closed by button");
            self.reload_settings();
        }
    }

    pub(super) fn child_wake(&self) -> Option<Instant> {
        self.child.as_ref().map(|_| Instant::now() + ADOPT_EVERY)
    }

    /// A game in exclusive full screen minimizes when the panel opens over it, which leaves
    /// the panel stranded over the launcher. The launcher's own panel takes its place.
    fn adopt_panel(&mut self) {
        if self.child.is_none() {
            return;
        }
        if !self.running_minimized() {
            return;
        }
        buttons::note("game minimized: panel moves to the launcher");
        self.close_child();
        self.show_launcher();
        self.canvas.window_mut().restore();
        os::to_front();
        self.focus_regained();
        self.fit_screen();
        self.keep_drawing();
        self.toggle_panel();
    }

    fn reap_child(&mut self) {
        if let Some(end) = self.child.as_ref().and_then(|c| c.ended.try_recv().ok()) {
            buttons::note(&format!("panel: ended, {end}"));
            self.child = None;
            self.reload_settings();
        }
    }

    /// The panel saves what is chosen in it; do not write over that with older values.
    fn reload_settings(&mut self) {
        self.settings = crate::settings::load();
    }

    /// Turns this process into the panel: nothing else is drawn, and it ends when closed.
    pub fn start_overlay(&mut self, sc: f32) {
        end_with_the_launcher();
        self.overlay = Some(Overlay {
            sc,
            used: Instant::now(),
            raised: Instant::now(),
        });
        self.boot_done = true;
        self.settings.boot_animation = false;
        self.open_panel();
    }

    /// Once the window is shown: keep it above everything, without the focus.
    pub fn float_overlay(&mut self) {
        let (w, h) = self.canvas.window().size();
        let radius = self.overlay.as_ref().map_or(0.0, |o| 28.0 * o.sc);
        os::round_corners(w, h, radius.round() as u32);
        os::float_above();
        buttons::note(&format!("panel: window {}", os::describe()));
    }

    /// The panel process has nothing left to show.
    pub fn overlay_done(&self) -> bool {
        (self.overlay.is_some() && self.panel.is_none())
            || (self.popup_only.is_some() && self.volume_popup.is_none())
    }

    /// A button, stick or touch reached us.
    pub fn input_seen(&mut self) {
        if let Some(o) = self.overlay.as_mut() {
            o.used = Instant::now();
        }
    }

    pub(super) fn overlay_wake(&self) -> Option<Instant> {
        self.overlay
            .as_ref()
            .map(|o| (o.used + IDLE).min(o.raised + RAISE))
    }

    /// Whether this is the panel process: losing or gaining the focus changes nothing.
    pub(super) fn overlay_open(&self) -> bool {
        self.overlay.is_some() || self.popup_only.is_some()
    }
}

#[cfg(windows)]
pub(super) mod os {
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_MENU};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
        GetWindowThreadProcessId, IsWindowVisible, SetForegroundWindow, SetWindowLongPtrW,
        SetWindowPos, GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SWP_SHOWWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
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

    /// Cuts the window to a rounded rectangle.
    pub fn round_corners(w: u32, h: u32, radius: u32) {
        let Some(window) = ours() else { return };
        // SAFETY: our own window; the system owns the region once it is set.
        unsafe {
            let (w, h, d) = (w as i32, h as i32, 2 * radius as i32);
            let region = CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d);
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

    /// Puts the panel back above the other windows.
    pub fn raise() {
        order(HWND_TOPMOST);
    }

    /// Where our window is, or that there is none to be seen.
    pub fn describe() -> String {
        let Some(window) = ours() else {
            return "not visible".to_string();
        };
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: our own window and a valid rectangle to fill.
        unsafe { GetWindowRect(window, &mut r) };
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        format!("{w}x{h} at {},{}", r.left, r.top)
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
    /// does not take it from the game either), and out of the task switcher.
    pub fn float_above() {
        if let Some(window) = ours() {
            // SAFETY: changes style bits of our own window.
            unsafe {
                let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
                let bits = (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize;
                SetWindowLongPtrW(window, GWL_EXSTYLE, style | bits);
            }
        }
        order(HWND_TOPMOST);
    }

    /// Puts our window in front. Only calls that return even when the program in front is
    /// not answering.
    pub fn to_front() {
        // Windows only lets the process that had the last input take the foreground.
        claim_foreground();
        order(HWND_NOTOPMOST);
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
}

#[cfg(not(windows))]
pub(super) mod os {
    pub fn foreground() -> usize {
        0
    }
    pub fn in_front() -> Option<bool> {
        None
    }
    pub fn to_front() {}
    pub fn float_above() {}
    pub fn raise() {}
    pub fn describe() -> String {
        String::new()
    }
    pub fn round_corners(_: u32, _: u32, _: u32) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_sits_at_the_right() {
        assert_eq!(place(1920, 1080, 1.0, 640.0), (1256, 24, 640, 1032));
    }
}

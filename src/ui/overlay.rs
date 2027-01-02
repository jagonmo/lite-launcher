//! The quick panel over a game. It is a window of its own, in a process of its own: on top of
//! everything. While shown it takes the focus, so that the game stops reading the controller,
//! and gives it back when it hides; over a game in exclusive full screen it leaves the focus
//! alone, as that game would minimize. The process
//! starts with the launcher and stays, its window hidden until it is asked for, so nothing
//! is created on top of a game. The launcher writes `show` and `hide` to it and it answers
//! `closed` when it hides by itself; it ends when the launcher does.

use std::io::{BufRead, Write};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::mpsc::Receiver;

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
    shown: bool,
    /// The window the focus was taken from.
    back: Option<usize>,
    /// The game paused by us. Shared with the thread that ends this process.
    paused: Paused,
    /// What the launcher asks for.
    commands: Receiver<Ask>,
}

type Paused = std::sync::Arc<std::sync::Mutex<Option<u32>>>;

/// Lets the game go on, if it was paused.
fn let_go(paused: &Paused) {
    let game = paused.lock().ok().and_then(|mut p| p.take());
    if let Some(game) = game {
        crate::screen::unpause(game);
    }
}

/// The launcher's hold on the panel process.
pub(super) struct Child {
    /// Closing this tells the panel to end.
    stdin: Option<ChildStdin>,
    shown: bool,
    /// The game the panel was told to pause.
    paused: Option<u32>,
    events: Receiver<Event>,
}

/// News from the panel process.
enum Event {
    /// It hid itself.
    Closed,
    Ended(String),
}

/// What the launcher asks of the panel.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ask {
    Show,
    /// Show without taking the focus, for games that minimize without it.
    ShowAside,
    /// Show with this process, the game, paused; it has nothing to read the controller with.
    ShowPaused(u32),
    /// Hide, and give the focus back to the game.
    Hide,
    /// Hide; the launcher is taking the screen.
    Drop,
}

/// A line from the launcher to the panel.
fn command(line: &str) -> Option<Ask> {
    match line.trim() {
        "show" => Some(Ask::Show),
        "aside" => Some(Ask::ShowAside),
        "hide" => Some(Ask::Hide),
        "drop" => Some(Ask::Drop),
        other => {
            let process = other.strip_prefix("pause ")?;
            process.parse().ok().map(Ask::ShowPaused)
        }
    }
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

/// In the panel process: hands over what the launcher asks, and ends the process when the
/// launcher closes our input. It ends even if the main thread is stuck.
fn listen_to_launcher(
    wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    paused: Paused,
) -> Receiver<Ask> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Some(ask) = command(&line) {
                let _ = tx.send(ask);
                if let Some(wake) = &wake {
                    wake();
                }
            }
        }
        let_go(&paused);
        std::process::exit(0);
    });
    rx
}

impl App {
    /// Starts listening for the handheld's extra buttons.
    pub(super) fn listen_buttons(&mut self) {
        if let Some(wake) = self.wake.clone() {
            buttons::spawn(self.button_ch.0.clone(), move || wake());
        }
    }

    pub(super) fn poll_buttons(&mut self) {
        while let Some(ask) = self
            .overlay
            .as_ref()
            .and_then(|o| o.commands.try_recv().ok())
        {
            self.answer(ask);
        }
        if let Some(o) = self.overlay.as_mut() {
            if o.shown && o.raised.elapsed() >= RAISE {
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
                Press::Menu if self.panel_floating() => self.close_child(Ask::Hide),
                // Ask the system which window is in front: a missed focus event must not
                // open the panel behind the game.
                Press::Menu if os::in_front().unwrap_or(self.focused) => self.toggle_panel(),
                Press::Menu => self.open_child(),
                // The ROG button goes to the launcher and, from there, back to the game.
                Press::Home => {
                    self.close_child(Ask::Drop);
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
                    self.come_to_launcher();
                    buttons::note(&format!("front now: {}", crate::screen::front_name()));
                }
            }
            self.dirty = true;
        }
        self.poll_child();
        self.adopt_panel();
        if self
            .overlay
            .as_ref()
            .is_some_and(|o| o.shown && o.used.elapsed() >= IDLE)
        {
            buttons::note("panel: closed, no input");
            self.close_panel();
        }
        // Closed with B or for lack of input: hide, and tell the launcher.
        if self.overlay.as_ref().is_some_and(|o| o.shown) && self.panel.is_none() {
            self.answer(Ask::Hide);
            let _ = writeln!(std::io::stdout(), "closed");
        }
    }

    /// In the panel process: shows or hides the window.
    fn answer(&mut self, ask: Ask) {
        let Some(o) = self.overlay.as_mut() else {
            return;
        };
        if matches!(ask, Ask::Hide | Ask::Drop) {
            // While our window is still there: only the one in front may hand the focus on.
            if let Some(window) = o.back.take().filter(|_| ask == Ask::Hide) {
                os::give_back(window);
            }
            o.shown = false;
            let paused = o.paused.clone();
            self.canvas.window_mut().hide();
            self.close_panel();
            if ask == Ask::Hide {
                // The button that closed the panel is not for the game.
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(200));
                    let_go(&paused);
                });
            } else {
                let_go(&paused);
            }
            return;
        }
        // A game still waiting to go on from the last time.
        let_go(&o.paused);
        if let Ask::ShowPaused(game) = ask {
            let done = crate::screen::pause(game);
            buttons::note(&format!("panel: game paused: {done}"));
            if let Some(mut p) = o.paused.lock().ok().filter(|_| done) {
                *p = Some(game);
            }
        }
        o.shown = true;
        o.used = Instant::now();
        // The screen or the settings may have changed while hidden.
        let window = self.canvas.window_mut();
        if let Ok(screen) = window.subsystem().display_bounds(0) {
            let (x, y, w, h, sc) = window_rect(screen.width(), screen.height());
            window.set_position(
                sdl2::video::WindowPos::Positioned(screen.x() + x),
                sdl2::video::WindowPos::Positioned(screen.y() + y),
            );
            let _ = window.set_size(w, h);
            o.sc = sc;
        }
        self.reload_settings();
        self.tick_clock();
        self.focused = true;
        self.open_panel();
        self.render();
        self.canvas.window_mut().show();
        self.float_overlay();
        let back = (ask == Ask::Show).then(os::take_focus).flatten();
        buttons::note(&format!("panel: took the focus: {}", back.is_some()));
        if let Some(o) = self.overlay.as_mut() {
            o.back = back.or(o.back);
        }
        self.dirty = true;
    }

    /// Whether this is the panel process with nothing on screen.
    pub fn asleep(&self) -> bool {
        self.overlay.as_ref().is_some_and(|o| !o.shown)
    }

    /// Waits to be asked for. Not in SDL's own wait: with a controller connected that one
    /// wakes every millisecond.
    pub fn doze(&mut self, at_most: Duration) {
        if let Some(Ok(ask)) = self
            .overlay
            .as_ref()
            .map(|o| o.commands.recv_timeout(at_most))
        {
            self.answer(ask);
        }
    }

    /// Starts the panel process, hidden, unless it is already running.
    pub(super) fn start_panel_process(&mut self) {
        if self.child.is_some() {
            return;
        }
        let (Ok(exe), Some(wake)) = (std::env::current_exe(), self.wake.clone()) else {
            return;
        };
        let spawned = Command::new(exe)
            .arg(FLAG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn();
        let mut child = match spawned {
            Ok(c) => c,
            Err(e) => return buttons::note(&format!("panel: did not start: {e}")),
        };
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let (tx, events) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            if let Some(out) = stdout {
                for line in std::io::BufReader::new(out).lines() {
                    let Ok(line) = line else { break };
                    if line.trim() == "closed" {
                        let _ = tx.send(Event::Closed);
                        wake();
                    }
                }
            }
            let end = child
                .wait()
                .map_or_else(|e| e.to_string(), |s| s.to_string());
            let _ = tx.send(Event::Ended(end));
            wake();
        });
        self.child = Some(Child {
            stdin,
            shown: false,
            paused: None,
            events,
        });
    }

    pub(super) fn panel_floating(&self) -> bool {
        self.child.as_ref().is_some_and(|c| c.shown)
    }

    /// Writes a line to the panel process; `false` if it is gone.
    fn tell_panel(&mut self, line: &str) -> bool {
        self.child
            .as_mut()
            .and_then(|c| c.stdin.as_mut())
            .is_some_and(|i| writeln!(i, "{line}").and_then(|()| i.flush()).is_ok())
    }

    /// Opens the panel over whatever is on screen.
    fn open_child(&mut self) {
        buttons::note(&format!("front: {}", crate::screen::front_name()));
        self.remember_game(os::foreground());
        let may_focus = self.panel_may_take_focus();
        let pause = self.game_to_pause();
        let ask = match pause {
            Some(game) => format!("pause {game}"),
            None if may_focus => "show".to_string(),
            None => "aside".to_string(),
        };
        self.start_panel_process();
        if !self.tell_panel(&ask) {
            // It died without our noticing: a new one.
            self.child = None;
            self.start_panel_process();
            if !self.tell_panel(&ask) {
                return;
            }
        }
        if let Some(c) = self.child.as_mut() {
            c.shown = true;
            c.paused = pause;
        }
        buttons::note("panel: shown");
    }

    fn close_child(&mut self, how: Ask) {
        if !self.panel_floating() {
            return;
        }
        self.tell_panel(if how == Ask::Drop { "drop" } else { "hide" });
        if let Some(c) = self.child.as_mut() {
            (c.shown, c.paused) = (false, None);
        }
        buttons::note("panel: closed by button");
        self.reload_settings();
    }

    pub(super) fn child_wake(&self) -> Option<Instant> {
        self.panel_floating().then(|| Instant::now() + ADOPT_EVERY)
    }

    /// A game in exclusive full screen may minimize when the panel shows over it, which
    /// leaves the panel stranded over the launcher. The launcher's own panel takes its place.
    fn adopt_panel(&mut self) {
        if !self.panel_floating() || !self.running_minimized() {
            return;
        }
        buttons::note("game minimized: panel moves to the launcher");
        self.game_minimized();
        self.close_child(Ask::Drop);
        self.come_to_launcher();
        self.toggle_panel();
    }

    fn poll_child(&mut self) {
        while let Some(event) = self.child.as_ref().and_then(|c| c.events.try_recv().ok()) {
            match event {
                Event::Closed => {
                    if let Some(c) = self.child.as_mut() {
                        (c.shown, c.paused) = (false, None);
                    }
                    buttons::note("panel: closed itself");
                }
                Event::Ended(end) => {
                    buttons::note(&format!("panel: ended, {end}"));
                    // It may have died with the game paused.
                    if let Some(game) = self.child.as_ref().and_then(|c| c.paused) {
                        crate::screen::unpause(game);
                    }
                    self.child = None;
                }
            }
            self.reload_settings();
        }
    }

    /// The panel saves what is chosen in it; do not write over that with older values.
    fn reload_settings(&mut self) {
        self.settings = crate::settings::load();
        self.s = i18n::strings(i18n::resolve(self.settings.language));
    }

    /// Turns this process into the panel: nothing else is drawn, and it ends when closed.
    pub fn start_overlay(&mut self, sc: f32) {
        let paused = Paused::default();
        let commands = listen_to_launcher(self.wake.clone(), paused.clone());
        self.overlay = Some(Overlay {
            sc,
            used: Instant::now(),
            raised: Instant::now(),
            shown: false,
            back: None,
            paused,
            commands,
        });
        // No boot animation here, and not by changing the setting: the panel saves them all.
        self.boot_done = true;
        self.quick_start = true;
    }

    /// Once the window is shown: keep it above everything.
    pub fn float_overlay(&mut self) {
        let (w, h) = self.canvas.window().size();
        let radius = self.overlay.as_ref().map_or(0.0, |o| 28.0 * o.sc);
        os::round_corners(w, h, radius.round() as u32);
        os::float_above();
        buttons::note(&format!("panel: window {}", os::describe()));
    }

    /// The panel process has nothing left to show.
    pub fn overlay_done(&self) -> bool {
        self.popup_only.is_some() && self.volume_popup.is_none()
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
            .filter(|o| o.shown)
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
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        keybd_event, KEYEVENTF_KEYUP, VK_MENU, VK_RETURN,
    };
    use windows_sys::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN,
    };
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

    /// Keeps our window above the others and out of the task switcher. Showing it does not
    /// give it the focus; `take_focus` does that.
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

    /// Whether a game has the screen in exclusive full screen.
    pub fn exclusive() -> bool {
        let mut state = 0;
        // SAFETY: `state` is a valid number to fill.
        let known = unsafe { SHQueryUserNotificationState(&mut state) } >= 0;
        known && state == QUNS_RUNNING_D3D_FULL_SCREEN
    }

    /// Presses Alt+Enter in the program in front, which takes most games in and out of
    /// exclusive full screen.
    pub fn press_alt_enter() {
        const KEYS: [(u16, u8, u32); 4] = [
            (VK_MENU, 0x38, 0),
            (VK_RETURN, 0x1C, 0),
            (VK_RETURN, 0x1C, KEYEVENTF_KEYUP),
            (VK_MENU, 0x38, KEYEVENTF_KEYUP),
        ];
        for (key, scan, flags) in KEYS {
            // SAFETY: synthesizes key presses, each with its release.
            unsafe { keybd_event(key as u8, scan, flags, 0) };
        }
    }

    /// Takes the focus, so that the game stops reading the controller. Returns the window it
    /// was taken from, or `None` if it was left where it was.
    pub fn take_focus() -> Option<usize> {
        let window = ours()?;
        // A game in exclusive full screen minimizes when it loses the focus.
        if exclusive() {
            return None;
        }
        let before = foreground() as *mut c_void;
        if before.is_null() || before == window {
            return None;
        }
        // SAFETY: changes style bits of our own window, then asks for the focus.
        unsafe {
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
            SetWindowLongPtrW(window, GWL_EXSTYLE, style & !(WS_EX_NOACTIVATE as isize));
            claim_foreground();
            SetForegroundWindow(window);
        }
        (foreground() == window as usize).then_some(before as usize)
    }

    /// Hands the focus back, if it is still ours to hand.
    pub fn give_back(window: usize) {
        if ours().is_some_and(|w| w as usize == foreground()) {
            // SAFETY: a stale handle makes the call fail.
            unsafe { SetForegroundWindow(window as *mut c_void) };
        }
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
    pub fn take_focus() -> Option<usize> {
        None
    }
    pub fn give_back(_: usize) {}
    pub fn exclusive() -> bool {
        false
    }
    pub fn press_alt_enter() {}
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

    #[test]
    fn panel_commands() {
        assert_eq!(command("show\r"), Some(Ask::Show));
        assert_eq!(command("aside"), Some(Ask::ShowAside));
        assert_eq!(command("pause 42\r"), Some(Ask::ShowPaused(42)));
        assert_eq!(command("pause x"), None);
        assert_eq!(command("hide"), Some(Ask::Hide));
        assert_eq!(command("drop"), Some(Ask::Drop));
        assert_eq!(command("closed"), None);
    }
}

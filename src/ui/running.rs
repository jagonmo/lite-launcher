//! The game left running behind the launcher: its large card offers to go back to it.

use super::*;
use crate::borderless::care;
use crate::controls::Cmd;
use crate::screen;

/// Command-line flags of the fresh start after a game.
pub const AFTER_GAME_FLAG: &str = "--after-game";
pub const CLOSE_STEAM_FLAG: &str = "--close-steam";
pub const CLOSE_DESKTOP_FLAG: &str = "--close-desktop";
/// How long a game's window has to be gone to count as closed.
const GONE_FOR: Duration = Duration::from_millis(300);
/// How long, and how often, the launcher redraws after coming back from a game.
const REDRAW_FOR: Duration = Duration::from_secs(3);
const REDRAW_EVERY: Duration = Duration::from_millis(100);
/// How often a black screen is looked for while a game is open.
const RESCUE_EVERY: Duration = Duration::from_secs(2);

/// How often the game's window is checked while the launcher is in front.
const CHECK: Duration = Duration::from_millis(500);
/// A return later than this without the ROG button means the game has ended.
const STARTING: Duration = Duration::from_secs(15);
/// A game takes a moment to minimize itself after the launcher comes up.
const TIDY_AFTER: Duration = Duration::from_secs(1);

/// Whether `program` is the file we are running from.
fn is_litegame(program: &str) -> bool {
    let name = |p: &str| {
        p.rsplit(['\\', '/'])
            .next()
            .unwrap_or_default()
            .to_lowercase()
    };
    std::env::current_exe().is_ok_and(|e| name(&e.to_string_lossy()) == name(program))
}

pub(super) struct Running {
    /// The game's id in the library.
    pub(super) id: String,
    /// Its window; zero until the launcher is called from it.
    window: usize,
    since: Instant,
    /// The last window seen in front, already given the whole screen if it needed it.
    framed: usize,
    /// How many checks in a row that window has been in front.
    steady: u32,
    /// See `borderless::care`.
    care: u64,
    /// Alt+Enter was pressed in this session.
    pressed: bool,
    /// It was just seen minimizing: it is in exclusive full screen whatever Windows says.
    surely_exclusive: bool,
    /// It was in exclusive full screen when the panel last opened.
    was_exclusive: bool,
    /// It was asked to close; asking again ends its process.
    closing: bool,
    /// When the game was first seen gone.
    gone_since: Option<Instant>,
}

impl App {
    pub(super) fn track_game(&mut self, game: usize) {
        self.over_game = false;
        self.running = Some(Running {
            id: self.games[game].id.clone(),
            window: 0,
            since: Instant::now(),
            framed: 0,
            steady: 0,
            care: crate::borderless::care_of(&self.games[game].id),
            pressed: false,
            surely_exclusive: false,
            was_exclusive: false,
            closing: false,
            gone_since: None,
        });
    }

    /// Notes which window the game is in, before the launcher covers it.
    pub(super) fn remember_game(&mut self, window: usize) {
        let Some(r) = self.running.as_mut() else {
            return;
        };
        // The panel is another process of ours, and may have the focus over the game.
        if window == 0 || screen::is_ours(window) || is_litegame(&screen::program_of(window)) {
            return;
        }
        r.window = window;
        crate::borderless::learn(&r.id, &screen::program_of(window));
    }

    /// Whether the launcher is offering to resume a game that is not on screen, even if
    /// Windows never gave the launcher the focus.
    pub(super) fn waiting_to_resume(&self, front: usize) -> bool {
        self.over_game
            && self.running_alive()
            && self.running.as_ref().is_some_and(|r| r.window != front)
    }

    /// Puts the launcher on screen in place of a game, which is minimized and kept open.
    pub(super) fn come_to_launcher(&mut self) {
        self.show_launcher();
        self.minimize_game();
        self.canvas.window_mut().restore();
        super::overlay::os::to_front();
        self.focus_regained();
        self.fit_screen();
        self.keep_drawing();
    }

    /// Starts LiteGame again once a game has closed: what a full screen game does to the
    /// window, the graphics device and the focus does not survive a fresh start. Returns
    /// `false` if it could not, and this one carries on.
    fn restart_after_game(&mut self) -> bool {
        if !cfg!(windows) {
            return false;
        }
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let ours = [AFTER_GAME_FLAG, CLOSE_STEAM_FLAG, CLOSE_DESKTOP_FLAG];
        let mut args: Vec<_> = std::env::args_os()
            .skip(1)
            .filter(|a| !ours.iter().any(|f| a == f))
            .collect();
        args.push(AFTER_GAME_FLAG.into());
        if self.steam_launched && !self.steam_user {
            args.push(CLOSE_STEAM_FLAG.into());
        }
        #[cfg(windows)]
        if crate::platform::take_borrowed_shell() {
            args.push(CLOSE_DESKTOP_FLAG.into());
        }
        // Only the program in front can hand the front to the one it starts.
        super::overlay::os::to_front();
        match std::process::Command::new(exe).args(args).spawn() {
            Ok(_) => {
                crate::buttons::note("game closed: restarting");
                self.quit = true;
                true
            }
            Err(e) => {
                crate::buttons::note(&format!("restart failed: {e}"));
                false
            }
        }
    }

    /// This is the fresh start after a game: no boot animation, the screen's own mode and
    /// whatever the previous one still had to close.
    pub fn after_game(&mut self, close_steam: bool, close_desktop: bool) {
        self.quick_start = true;
        self.steam_launched = close_steam;
        self.restore_display();
        if close_desktop {
            self.send_control(Cmd::Console(true));
        }
        self.keep_drawing();
    }

    pub(super) fn running_minimized(&self) -> bool {
        self.running
            .as_ref()
            .is_some_and(|r| screen::minimized(r.window))
    }

    pub(super) fn running_alive(&self) -> bool {
        self.running
            .as_ref()
            .is_some_and(|r| screen::alive(r.window))
    }

    /// Brings the launcher up from a game, at the screen's own resolution.
    pub(super) fn show_launcher(&mut self) {
        self.close_splash();
        self.close_panel();
        self.menu = None;
        if self.display_changed.take().is_some() {
            self.restore_display();
        }
        screen::hide_minimized();
        self.tidy_soon();
        self.screen = Screen::Home;
        self.over_game = self.running_alive();
        self.rebuild_home();
        self.dirty = true;
    }

    /// Clears minimized windows off the screen in a moment.
    pub(super) fn tidy_soon(&mut self) {
        self.tidy_at = Some(Instant::now() + TIDY_AFTER);
    }

    /// Minimizes the running game, so that it lets go of the screen.
    pub(super) fn minimize_game(&mut self) {
        if let Some(r) = self.running.as_ref() {
            screen::minimize(r.window);
        }
    }

    /// Keeps drawing for a few seconds: the first frames after a game may be lost while the
    /// screen changes hands.
    pub(super) fn keep_drawing(&mut self) {
        self.redraw_until = Some(Instant::now() + REDRAW_FOR);
    }

    pub(super) fn redraw_wake(&self) -> Option<Instant> {
        self.redraw_until.map(|_| Instant::now() + REDRAW_EVERY)
    }

    pub(super) fn rescue_wake(&self) -> Option<Instant> {
        self.running.as_ref().map(|_| self.rescue_at)
    }

    /// Keeps the game out of exclusive full screen and its window without a frame. Each new
    /// window is looked at: a launcher of its own may come first.
    fn fit_game(&mut self) {
        /// Checks to wait before Alt+Enter, and after it: the game is still starting, and
        /// then changing its window.
        const SETTLED: u32 = 2;
        let window = super::overlay::os::foreground();
        let Some(r) = self.running.as_mut().filter(|_| self.settings.borderless) else {
            return;
        };
        if r.framed != window {
            (r.framed, r.steady) = (window, 0);
            let program = screen::program_of(window);
            let known = crate::borderless::needs_frame_removed(&program);
            if known {
                crate::borderless::learn(&r.id, &program);
            }
            if known || (r.care == care::ALT_ENTER && r.pressed) {
                screen::fill_screen(window);
            }
            return;
        }
        r.steady = r.steady.saturating_add(1);
        if r.steady != SETTLED || r.care != care::ALT_ENTER {
            return;
        }
        let exclusive = r.surely_exclusive || super::overlay::os::exclusive();
        // A game may also remember the window it was left in.
        if r.pressed || !exclusive {
            screen::fill_screen(window);
        } else if screen::front_game() == Some(true) {
            crate::buttons::note("game window: pressing Alt+Enter");
            super::overlay::os::press_alt_enter();
            (r.pressed, r.surely_exclusive, r.steady) = (true, false, 0);
        }
    }

    /// Called before the panel opens over the game: whether it may take the focus.
    pub(super) fn panel_may_take_focus(&mut self) -> bool {
        let Some(r) = self.running.as_mut() else {
            return true;
        };
        r.was_exclusive = super::overlay::os::exclusive();
        r.care == care::NONE
    }

    /// The process to pause while the panel is open: only the game we started, and in front.
    pub(super) fn game_to_pause(&self) -> Option<u32> {
        let front = super::overlay::os::foreground();
        let why_not = match &self.running {
            _ if !self.settings.pause_game => "the setting is off",
            None => "not started from here",
            Some(r) if r.window != front => "another window is in front",
            Some(_) if screen::front_game().is_none() => "not a game",
            Some(_) => {
                return screen::process_of(front);
            }
        };
        crate::buttons::note(&format!("panel: game not paused: {why_not}"));
        None
    }

    /// The panel made the game minimize: more care is taken from now on.
    pub(super) fn game_minimized(&mut self) {
        let Some(r) = self.running.as_mut() else {
            return;
        };
        r.framed = 0;
        // Alt+Enter not pressed yet: it is still worth trying.
        if r.care != care::ALT_ENTER || r.pressed {
            r.care = care::next(r.care, r.was_exclusive);
            r.pressed = false;
            crate::borderless::set_care(&r.id, r.care);
        }
        r.surely_exclusive = true;
        crate::buttons::note(&format!(
            "game window: care {}, exclusive {}",
            r.care, r.was_exclusive
        ));
    }

    /// Without the desktop, a game that closes or minimizes can leave nothing at all on
    /// screen, with no word to the launcher. Looks for that and comes back.
    pub(super) fn rescue_black_screen(&mut self) {
        if self.focused || self.running.is_none() || self.splash.is_some() || self.booting() {
            self.rescue_seen = false;
            return;
        }
        if self.rescue_at > Instant::now() {
            return;
        }
        self.rescue_at = Instant::now() + RESCUE_EVERY;
        self.fit_game();
        // Twice in a row: a game changing screen modes shows nothing for a moment.
        let black = screen::nothing_in_front();
        if !std::mem::replace(&mut self.rescue_seen, black) || !black {
            return;
        }
        self.rescue_seen = false;
        crate::buttons::note("nothing on screen: back to the launcher");
        self.come_to_launcher();
    }

    pub(super) fn resume_game(&mut self) {
        self.redraw_until = None;
        self.tidy_at = None;
        self.over_game = false;
        let Some(window) = self.running.as_ref().map(|r| r.window) else {
            return;
        };
        if self.apply_game_display() {
            self.display_changed = Some(Instant::now());
        }
        screen::switch_to(window);
        self.dirty = true;
    }

    /// Whether the running game has already been asked to close.
    pub(super) fn closing_game(&self) -> bool {
        self.running.as_ref().is_some_and(|r| r.closing)
    }

    /// Asks the running game to close, as Alt+F4 would; the second time, ends its process.
    /// `poll_running` notices that it is gone.
    pub(super) fn close_game(&mut self) {
        let Some(r) = self.running.as_mut() else {
            return;
        };
        let force = std::mem::replace(&mut r.closing, true);
        let done = if force {
            screen::kill(r.window)
        } else {
            screen::close(r.window)
        };
        crate::buttons::note(&format!("close game: force {force}, sent {done}"));
        let message = if done {
            self.s.closing_game
        } else {
            self.s.close_failed
        };
        self.set_status(message.to_string());
    }

    /// Forgets a game that has closed.
    pub(super) fn poll_running(&mut self) {
        if let Some(until) = self.redraw_until {
            self.dirty = true;
            // The game lets go of the screen a moment later, and Windows may then hand the
            // focus elsewhere: without it the controller does not reach the launcher.
            if super::overlay::os::in_front() == Some(false) {
                super::overlay::os::to_front();
            }
            if until <= Instant::now() {
                self.redraw_until = None;
                crate::buttons::note(&format!("front after: {}", screen::front_name()));
                // A game in exclusive full screen keeps its mode until it is minimized, so
                // the first attempt to go back to the screen's own may have been refused.
                if super::overlay::os::in_front() != Some(false) {
                    self.restore_display();
                    self.fitted = None;
                    self.fit_screen();
                }
            }
        }
        if self.tidy_at.is_some_and(|t| t <= Instant::now()) {
            self.tidy_at = None;
            for line in screen::tuck_away().iter().take(6) {
                crate::buttons::note(line);
            }
        }
        let ended = self.running.as_ref().is_some_and(|r| {
            if r.window != 0 {
                !screen::alive(r.window)
            } else {
                self.focused
                    && self.overlay.is_none()
                    && self.splash.is_none()
                    && r.since.elapsed() >= STARTING
            }
        });
        if !ended {
            if let Some(r) = self.running.as_mut() {
                r.gone_since = None;
            }
            return;
        }
        // A game may swap its window for another one: give it a moment before acting.
        let Some(r) = self.running.as_mut() else {
            return;
        };
        if r.gone_since.get_or_insert_with(Instant::now).elapsed() < GONE_FOR {
            return;
        }
        if screen::front_game() == Some(true) {
            r.window = 0;
            r.gone_since = None;
            return;
        }
        if self.restart_after_game() {
            self.running = None;
        } else {
            crate::buttons::note("game closed: tidying");
            self.send_control(Cmd::Tidy);
            self.sweep();
            self.running = None;
            self.over_game = false;
            self.rebuild_home();
            // The closed game may leave nothing in front, and no focus report either.
            super::overlay::os::to_front();
            self.focus_regained();
            self.fit_screen();
            self.keep_drawing();
            self.dirty = true;
        }
    }

    pub(super) fn running_wake(&self) -> Option<Instant> {
        self.running
            .as_ref()
            .filter(|r| r.window != 0 || r.gone_since.is_some())
            .map(|r| match r.gone_since {
                Some(gone) => gone + GONE_FOR,
                None => Instant::now() + CHECK,
            })
    }

    /// Whether `id` is the game left open behind the launcher.
    pub(super) fn left_running(&self, id: &str) -> bool {
        self.over_game && self.running.as_ref().is_some_and(|r| r.id == id)
    }

    /// For `--screenshot --resume`.
    pub fn test_open_resume(&mut self) {
        if let Some(&game) = self.recents.first() {
            self.track_game(game);
            self.over_game = true;
            self.rebuild_home();
        }
    }
}

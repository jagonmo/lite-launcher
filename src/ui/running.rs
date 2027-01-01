//! The game left running behind the launcher: a card with its last picture to go back to it.

use super::*;
use crate::controls::Cmd;
use crate::screen;

/// Command-line flags of the fresh start after a game.
pub const AFTER_GAME_FLAG: &str = "--after-game";
pub const CLOSE_STEAM_FLAG: &str = "--close-steam";
pub const CLOSE_DESKTOP_FLAG: &str = "--close-desktop";
/// How long a game's window has to be gone to count as closed.
const GONE_FOR: Duration = Duration::from_secs(2);
/// How long, and how often, the launcher redraws after coming back from a game.
const REDRAW_FOR: Duration = Duration::from_secs(3);
const REDRAW_EVERY: Duration = Duration::from_millis(100);
/// How often a black screen is looked for while a game is open.
const RESCUE_EVERY: Duration = Duration::from_secs(2);

/// How often the game's window is checked while the launcher is in front.
const CHECK: Duration = Duration::from_secs(2);
/// A return later than this without the ROG button means the game has ended.
const STARTING: Duration = Duration::from_secs(15);
/// A game takes a moment to minimize itself after the launcher comes up.
const TIDY_AFTER: Duration = Duration::from_secs(1);
/// Key of the picture among the textures.
const SHOT: &str = "running:shot";

pub(super) struct Running {
    /// The game's id in the library.
    pub(super) id: String,
    /// Its window; zero until the launcher is called from it.
    window: usize,
    shot: Option<RgbaImage>,
    since: Instant,
    /// When the game was first seen gone.
    gone_since: Option<Instant>,
}

impl App {
    pub(super) fn track_game(&mut self, game: usize) {
        self.arts.remove(SHOT);
        self.resume_open = false;
        self.running = Some(Running {
            id: self.games[game].id.clone(),
            window: 0,
            shot: None,
            since: Instant::now(),
            gone_since: None,
        });
    }

    /// Notes which window the game is in and what it shows, before the launcher covers it.
    pub(super) fn remember_game(&mut self, window: usize) {
        let Some(r) = self.running.as_mut() else {
            return;
        };
        if window == 0 || screen::is_ours(window) {
            return;
        }
        r.window = window;
        if let Some(shot) = screen::capture() {
            r.shot = Some(shot);
            self.arts.remove(SHOT);
        }
    }

    /// Whether the launcher is offering to resume a game that is not on screen, even if
    /// Windows never gave the launcher the focus.
    pub(super) fn waiting_to_resume(&self, front: usize) -> bool {
        self.resume_open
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
        self.resume_open = self.running_alive();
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
        self.resume_open = false;
        let Some(window) = self.running.as_ref().map(|r| r.window) else {
            return;
        };
        if self.apply_game_display() {
            self.display_changed = Some(Instant::now());
        }
        screen::switch_to(window);
        self.dirty = true;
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
            self.resume_open = false;
            self.arts.remove(SHOT);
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
            .map(|_| Instant::now() + CHECK)
    }

    /// Where the card's Resume and Hide buttons are, and the card itself.
    pub(super) fn draw_resume(&mut self, l: &Lay) {
        if !self.resume_open || self.screen != Screen::Home || self.panel.is_some() {
            return;
        }
        let Some(r) = self.running.as_ref() else {
            return;
        };
        let game = self.games.iter().position(|g| g.id == r.id);
        let name = game.map_or_else(String::new, |i| self.games[i].name.clone());
        let sc = l.sc;
        self.hits.clear();
        fill(&mut self.canvas, 0.0, 0.0, l.w, l.h, BG, 0.78);

        let (cw, ch) = ((1000.0 * sc).round(), (780.0 * sc).round());
        let (cx, cy) = (((l.w - cw) / 2.0).round(), ((l.h - ch) / 2.0).round());
        let card = self.shape(format!("rr:{cw:.0}x{ch:.0}:run"), || {
            gfx::round_rect(cw as u32, ch as u32, 28.0 * sc)
        });
        self.draw_shape(&card, cx, cy, cw, ch, 1.0, (18, 20, 28));

        // The last picture of the game, or its cover when the screen could not be read.
        let (bw, bh) = (cw - 80.0 * sc, 540.0 * sc);
        let (bx, by) = (cx + 40.0 * sc, cy + 36.0 * sc);
        if !self.arts.contains_key(SHOT) {
            let shot = self.running.as_ref().and_then(|r| r.shot.as_ref());
            if let Some(t) = shot.and_then(|s| upload(&self.tc, s)) {
                self.arts.insert(SHOT.to_string(), t);
            }
        }
        if let Some(t) = self.arts.get_mut(SHOT) {
            let k = (bw / t.w as f32).min(bh / t.h as f32);
            let (w, h) = (t.w as f32 * k, t.h as f32 * k);
            let (x, y) = (bx + (bw - w) / 2.0, by + (bh - h) / 2.0);
            blit(&mut self.canvas, t, x, y, w, h, 1.0, WHITE);
        } else if let Some(game) = game {
            let (w, h) = ((360.0 * sc).round(), bh.round());
            let key = self.art(Kind::Cover, game, w, h, 16.0 * sc);
            if let Some(t) = self.arts.get_mut(&key) {
                blit(
                    &mut self.canvas,
                    t,
                    bx + (bw - w) / 2.0,
                    by,
                    w,
                    h,
                    1.0,
                    WHITE,
                );
            }
        }

        let title = if name.is_empty() {
            self.s.running.to_string()
        } else {
            format!("{} · {name}", self.s.running)
        };
        let title = self.fit(&title, 36.0 * sc, bw);
        self.draw_text(
            &title,
            36.0 * sc,
            false,
            None,
            bx,
            by + bh + 22.0 * sc,
            WHITE,
            1.0,
        );

        let acc = self.settings.accent;
        let (pw, ph) = ((300.0 * sc).round(), (72.0 * sc).round());
        let y = cy + ch - ph - 26.0 * sc;
        let buttons = [
            (self.s.resume, acc, Hit::Resume),
            (self.s.hide, (52, 58, 76), Hit::HideResume),
        ];
        for (i, (label, color, hit)) in buttons.into_iter().enumerate() {
            let x = cx + cw / 2.0 - pw - 12.0 * sc + i as f32 * (pw + 24.0 * sc);
            let pill = self.shape(format!("pill:{pw:.0}x{ph:.0}"), || {
                gfx::round_rect(pw as u32, ph as u32, ph / 2.0)
            });
            self.draw_shape(&pill, x, y, pw, ph, 1.0, color);
            let text = format!("{}  {label}", if i == 0 { "A" } else { "B" });
            let (tw, th) = self.text_size(&text, 32.0 * sc, true);
            let (tx, ty) = (x + (pw - tw) / 2.0, y + (ph - th) / 2.0);
            self.draw_text(&text, 32.0 * sc, true, None, tx, ty, WHITE, 1.0);
            self.hits.push((hit, (x, y, pw, ph)));
        }
    }

    /// For `--screenshot --resume`.
    pub fn test_open_resume(&mut self) {
        if let Some(&game) = self.recents.first() {
            self.track_game(game);
            self.resume_open = true;
        }
    }
}

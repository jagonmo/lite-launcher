//! Disc shown over the screen while a game starts: its cover, cut round, drops into a slot.

use super::*;

/// How long the disc takes to go in.
const INSERT: f32 = 0.75;
/// Give up waiting for the game to take the screen.
const TIMEOUT: Duration = Duration::from_secs(120);
/// How often the window in front is checked while waiting.
const CHECK: Duration = Duration::from_millis(500);
/// Checks in a row that show the game: a full-screen window, or any other that stays.
const FULL_SCREEN_CHECKS: u32 = 2;
const WINDOW_CHECKS: u32 = 16;
/// A return sooner than this is the game still starting, so its screen mode is kept.
const MIN_PLAY: Duration = Duration::from_secs(15);

pub(super) struct Splash {
    game: usize,
    since: Instant,
    clicked: bool,
    next_check: Instant,
    full: u32,
    other: u32,
    /// The screen mode for games has been applied.
    display_set: bool,
}

/// Counts what is in front (see `screen::front_game`); `true` once the game is there.
fn game_is_up(front: Option<bool>, full: &mut u32, other: &mut u32) -> bool {
    *full = if front == Some(true) { *full + 1 } else { 0 };
    *other = if front.is_some() { *other + 1 } else { 0 };
    *full >= FULL_SCREEN_CHECKS || *other >= WINDOW_CHECKS
}

/// How far in the disc is (0 to 1) at `t` seconds: falls fast, then settles.
fn inserted(t: f32) -> f32 {
    let x = (t / INSERT).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl App {
    /// Called after a game was launched: shows the disc and sets the screen for games.
    pub(super) fn game_started(&mut self, game: usize) {
        self.splash = Some(Splash {
            game,
            since: Instant::now(),
            clicked: false,
            next_check: Instant::now() + CHECK,
            full: 0,
            other: 0,
            display_set: false,
        });
        self.track_game(game);
        self.dirty = true;
    }

    /// Back in the launcher: the screen goes back to normal after playing. The disc
    /// stays until the game is seen, because store clients open a window while the game
    /// starts and hand the focus back when it closes, which would flash the home screen.
    pub(super) fn game_over(&mut self) {
        if self
            .display_changed
            .is_some_and(|t| t.elapsed() >= MIN_PLAY)
        {
            self.display_changed = None;
            self.restore_display();
        }
    }

    pub(super) fn close_splash(&mut self) -> bool {
        let open = self.splash.take().is_some();
        self.dirty |= open;
        open
    }

    pub(super) fn splash_wake(&self) -> Option<Instant> {
        self.splash.as_ref().map(|s| s.next_check)
    }

    /// Takes the disc away once the game has the screen, or gives up on it.
    pub(super) fn poll_splash(&mut self) {
        let Some(sp) = self.splash.as_mut() else {
            return;
        };
        let now = Instant::now();
        if now < sp.next_check {
            return;
        }
        sp.next_check = now + CHECK;
        // The screen blanks while its mode changes: wait until the disc is in.
        if !sp.display_set && sp.since.elapsed().as_secs_f32() >= INSERT {
            sp.display_set = true;
            if self.apply_game_display() {
                self.display_changed = Some(Instant::now());
            }
        }
        let Some(sp) = self.splash.as_mut() else {
            return;
        };
        if game_is_up(crate::screen::front_game(), &mut sp.full, &mut sp.other) {
            crate::buttons::note(&format!("game seen: {}", crate::screen::front_name()));
            let game = sp.game;
            if let Some(g) = self.games.get(game) {
                let front = super::overlay::os::foreground();
                crate::borderless::learn(&g.id, &crate::screen::program_of(front));
            }
            self.close_splash();
        } else if sp.since.elapsed() >= TIMEOUT {
            crate::buttons::note("game not seen after 2 minutes");
            let game = sp.game;
            self.close_splash();
            if let Some(g) = self.games.get(game) {
                let text = i18n::fill(self.s.failed, &g.name);
                self.set_status(text);
            }
        }
    }

    /// For `--screenshot --splash`.
    pub fn test_open_splash(&mut self) {
        if !self.games.is_empty() {
            self.splash = Some(Splash {
                game: self.recents.first().copied().unwrap_or(0),
                since: Instant::now() - Duration::from_secs(2),
                clicked: true,
                next_check: Instant::now() + CHECK,
                full: 0,
                other: 0,
                display_set: true,
            });
        }
    }

    /// A filled circle of diameter `d`.
    fn round(&mut self, d: f32) -> String {
        self.shape(format!("disc:{d:.0}"), || {
            gfx::round_rect(d as u32, d as u32, d / 2.0)
        })
    }

    pub(super) fn draw_splash(&mut self, l: &Lay) {
        let Some(sp) = self.splash.as_mut() else {
            return;
        };
        let t = sp.since.elapsed().as_secs_f32();
        let click = !sp.clicked && t >= INSERT;
        sp.clicked |= click;
        let game = sp.game;
        if game >= self.games.len() {
            return;
        }
        if click && self.settings.boot_sound {
            if let (Some(audio), Some(wav)) = (&self.audio, sound::parse_wav(sound::INSERT)) {
                self.playing = sound::play(audio, &wav);
            }
        }
        if t < INSERT {
            self.animating = true;
            self.anim_reason = "splash";
        }
        let sc = l.sc;
        let acc = self.settings.accent;
        // The current screen stays behind, dimmed so the disc stands out.
        let veil = 0.62 * clamp01(t / 0.2);
        fill(&mut self.canvas, 0.0, 0.0, l.w, l.h, BG, veil);

        // The disc: the cover cut round, turning as it falls.
        let d = (500.0 * sc).round();
        let cx = (l.w / 2.0).round();
        let slot = (l.h * 0.70).round();
        let gone_in = inserted(t);
        let cy = (slot - d * 0.25 - 480.0 * sc * (1.0 - gone_in)).round();
        let turn = -200.0 * (1.0 - gone_in);
        // Whatever is below the slot is inside it.
        self.canvas
            .set_clip_rect(Rect::new(0, 0, l.w as u32, slot as u32));
        let (x, y) = (cx - d / 2.0, cy - d / 2.0);
        let rim = self.round(d);
        self.draw_shape(&rim, x, y, d, d, 1.0, (201, 210, 230));
        let inner = (d - 12.0 * sc).round();
        let cover = self.art(Kind::Cover, game, inner, inner, inner / 2.0);
        if let Some(tex) = self.arts.get_mut(&cover) {
            let white = (255, 255, 255);
            blit_rot(
                &mut self.canvas,
                tex,
                cx,
                cy,
                inner,
                inner,
                turn,
                1.0,
                white,
            );
        }
        // The hole in the middle, with its rim. A disc from a store has its icon there.
        for (size, color) in [(164.0, (201, 210, 230)), (144.0, (18, 20, 28))] {
            let h = (size * sc).round();
            let hole = self.round(h);
            self.draw_shape(&hole, cx - h / 2.0, cy - h / 2.0, h, h, 1.0, color);
        }
        let id = crate::stores::of_platform(&self.games[game].platform);
        let store = self.stores.iter().position(|s| Some(s.id) == id);
        if let Some(Some(icon)) = store.and_then(|i| self.store_tex.get_mut(i)) {
            let size = (92.0 * sc).round();
            let white = (255, 255, 255);
            blit_rot(&mut self.canvas, icon, cx, cy, size, size, turn, 1.0, white);
        }
        self.canvas.set_clip_rect(None);

        // The slot it goes into, lit once the disc is in.
        let (sw, sh) = (d + 90.0 * sc, 26.0 * sc);
        let sx = (l.w - sw) / 2.0;
        fill(&mut self.canvas, sx, slot, sw, sh, (30, 34, 46), 1.0);
        let lit = clamp01((t - INSERT) / 0.01);
        fill(&mut self.canvas, sx, slot, sw, 4.0 * sc, acc, lit);

        let name = i18n::fill(self.s.launching, &self.games[game].name);
        let name = self.fit(&name, 40.0 * sc, l.w - 2.0 * l.m);
        let (tw, th) = self.text_size(&name, 40.0 * sc, false);
        let (pw, ph) = ((tw + 64.0 * sc).round(), (th + 28.0 * sc).round());
        let pill = self.shape(format!("pill:{pw:.0}x{ph:.0}"), || {
            gfx::round_rect(pw as u32, ph as u32, ph / 2.0)
        });
        let (px, py) = ((l.w - pw) / 2.0, slot + 76.0 * sc);
        self.draw_shape(&pill, px, py, pw, ph, 0.95, (18, 20, 28));
        self.draw_text(
            &name,
            40.0 * sc,
            false,
            None,
            (l.w - tw) / 2.0,
            py + (ph - th) / 2.0,
            WHITE,
            1.0,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_the_game_to_be_in_front() {
        let (mut full, mut other) = (0, 0);
        assert!(!game_is_up(None, &mut full, &mut other));
        assert!(!game_is_up(Some(true), &mut full, &mut other));
        assert!(!game_is_up(None, &mut full, &mut other));
        assert!(!game_is_up(Some(true), &mut full, &mut other));
        assert!(game_is_up(Some(true), &mut full, &mut other));
        let (mut full, mut other) = (0, 0);
        for _ in 1..WINDOW_CHECKS {
            assert!(!game_is_up(Some(false), &mut full, &mut other));
        }
        assert!(game_is_up(Some(false), &mut full, &mut other));
    }

    #[test]
    fn disc_goes_in_and_stays() {
        assert_eq!(inserted(0.0), 0.0);
        assert!(inserted(INSERT / 2.0) > 0.4);
        assert_eq!(inserted(INSERT * 3.0), 1.0);
    }
}

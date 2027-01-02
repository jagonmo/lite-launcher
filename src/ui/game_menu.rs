//! Favorites: the per-game menu (X button: Play, close it if running, add/remove favorite, arrange favorites) and
//! arrange mode, where the focused favorite is moved with the arrows.

use super::*;

const MENU_W: f32 = 640.0;
const PANEL_BG: Rgb = (18, 20, 28);

impl App {
    // ---------------------------------------------------------------- favorites data

    fn is_favorite(&self, gi: usize) -> bool {
        self.favs.contains(&gi)
    }

    /// Adds the game at the end of the favorites, or removes it.
    fn toggle_favorite(&mut self, gi: usize) {
        let Some(id) = self.games.get(gi).map(|g| g.id.clone()) else {
            return;
        };
        if let Some(i) = self.settings.favorites.iter().position(|f| *f == id) {
            self.settings.favorites.remove(i);
        } else {
            self.settings.favorites.push(id);
        }
        self.save_favorites();
        self.rebuild_home();
    }

    fn save_favorites(&mut self) {
        if let Err(e) = crate::settings::save(&self.settings) {
            self.set_status(format!("settings.json: {e}"));
        }
    }

    /// Recomputes the home layout from the same games (keeps the focused game focused).
    pub(super) fn rebuild_home(&mut self) {
        // Remember the focused game before the list is taken out (set_games can't see it then).
        let id = self.focused_game().map(|g| g.id.clone());
        let games = std::mem::take(&mut self.games);
        self.set_games(games);
        if let Some(f) = id.and_then(|id| self.find_focus(&id)) {
            self.focus = Some(f);
        }
        let l = self.lay();
        self.follow_focus(&l);
        self.dirty = true;
    }

    /// Position of a focus in the favorites order (None if that card is not a favorite slot).
    fn fav_pos(&self, f: Focus) -> Option<usize> {
        if self.favs.is_empty() {
            return None;
        }
        match f {
            Focus::Feature => Some(0),
            Focus::Side(k) => Some(1 + k),
            Focus::Row(r, c)
                if self
                    .rows
                    .get(r)
                    .is_some_and(|(k, _)| k == ROW_MORE_FAVORITES) =>
            {
                Some(HERO_FAVORITES + c)
            }
            _ => None,
        }
        .filter(|&p| p < self.favs.len())
    }

    /// Swaps two favorites (positions in the visible order) and saves nothing yet.
    fn swap_favorites(&mut self, a: usize, b: usize) {
        let mut visible: Vec<String> = self
            .favs
            .iter()
            .map(|&i| self.games[i].id.clone())
            .collect();
        if a >= visible.len() || b >= visible.len() {
            return;
        }
        visible.swap(a, b);
        // Favorites of games that are not installed right now keep their place at the end.
        let hidden: Vec<String> = self
            .settings
            .favorites
            .iter()
            .filter(|id| !visible.contains(id))
            .cloned()
            .collect();
        visible.extend(hidden);
        self.settings.favorites = visible;
    }

    // ---------------------------------------------------------------- arrange mode

    pub(super) fn start_arrange(&mut self) {
        if self.favs.len() < 2 {
            return;
        }
        self.arranging = Some(self.settings.favorites.clone());
        self.rebuild_home(); // without the open game's card
        if self.focus.and_then(|f| self.fav_pos(f)).is_none() {
            self.focus = Some(Focus::Feature);
        }
        let l = self.lay();
        self.follow_focus(&l);
        self.dirty = true;
    }

    /// Moves the focused favorite one slot in direction `d`.
    pub(super) fn arrange_step(&mut self, f: Focus, d: Dir) {
        let l = self.lay();
        let Some(a) = self.fav_pos(f) else { return };
        let Some(b) = self.nav_target(&l, f, d).and_then(|t| self.fav_pos(t)) else {
            return;
        };
        self.swap_favorites(a, b);
        // The moved game stays focused (rebuild_home follows it by id).
        self.rebuild_home();
    }

    /// A: keep the new order; B: put it back as it was.
    pub(super) fn finish_arrange(&mut self, keep: bool) {
        let Some(orig) = self.arranging.take() else {
            return;
        };
        if keep {
            self.save_favorites();
        } else {
            self.settings.favorites = orig;
        }
        self.rebuild_home();
    }

    // ---------------------------------------------------------------- game menu

    pub(super) fn open_menu(&mut self) {
        let Some(gi) = self.focus.and_then(|f| self.game_at(f)) else {
            return;
        };
        self.menu = Some(GameMenu {
            game: gi,
            sel: 0,
            opened: Instant::now(),
        });
        self.dirty = true;
    }

    fn menu_items(&self) -> Vec<MenuItem> {
        let mut v = vec![MenuItem::Play, MenuItem::Favorite, MenuItem::Arrange];
        let game = self.menu.as_ref().and_then(|m| self.games.get(m.game));
        if game.is_some_and(|g| self.left_running(&g.id)) {
            v.insert(1, MenuItem::Close);
        }
        if game.is_some_and(|g| crate::artfetch::may_choose(g, &crate::artfetch::root())) {
            v.push(MenuItem::Cover);
        }
        // Games and apps added by hand can be removed from games.json here.
        if game.is_some_and(|g| library::custom::entry_path(g).is_some()) {
            v.push(MenuItem::Remove);
        }
        v
    }

    fn menu_enabled(&self, it: MenuItem) -> bool {
        it != MenuItem::Arrange || self.favs.len() >= 2
    }

    pub(super) fn menu_step(&mut self, d: Dir) {
        let n = self.menu_items().len();
        let enabled: Vec<bool> = self
            .menu_items()
            .iter()
            .map(|&i| self.menu_enabled(i))
            .collect();
        let Some(m) = self.menu.as_mut() else { return };
        let mut s = m.sel;
        loop {
            s = match d {
                Dir::Up if s > 0 => s - 1,
                Dir::Down if s + 1 < n => s + 1,
                _ => return,
            };
            if enabled[s] {
                m.sel = s;
                self.dirty = true;
                return;
            }
        }
    }

    pub(super) fn menu_confirm(&mut self) {
        let Some(m) = self.menu.take() else { return };
        let items = self.menu_items_for(m.game);
        let it = items[m.sel.min(items.len() - 1)];
        if !self.menu_enabled(it) {
            self.menu = Some(m);
            return;
        }
        self.dirty = true;
        match it {
            MenuItem::Play => self.launch_focused(),
            MenuItem::Close => self.close_game(),
            MenuItem::Favorite => self.toggle_favorite(m.game),
            MenuItem::Arrange => self.start_arrange(),
            MenuItem::Cover => self.pick_cover(m.game),
            MenuItem::Remove => self.remove_manual(m.game),
        }
    }

    /// Items for a game's menu (`menu_items` reads the open menu; this one doesn't need it open).
    fn menu_items_for(&mut self, gi: usize) -> Vec<MenuItem> {
        let open = self.menu.take();
        self.menu = Some(GameMenu {
            game: gi,
            sel: 0,
            opened: Instant::now(),
        });
        let v = self.menu_items();
        self.menu = open;
        v
    }

    /// Removes a game or app that was added by hand from games.json.
    fn remove_manual(&mut self, gi: usize) {
        let Some(g) = self.games.get(gi).cloned() else {
            return;
        };
        let Some(path) = library::custom::entry_path(&g) else {
            return;
        };
        match library::custom::remove(&crate::platform::config_file(), path) {
            Ok(true) => {
                self.rescan_now();
                self.set_status(i18n::fill(self.s.removed, &g.name));
            }
            Ok(false) => {}
            Err(e) => self.set_status(e),
        }
    }

    pub(super) fn close_menu(&mut self) {
        if self.menu.take().is_some() {
            self.dirty = true;
        }
    }

    pub(super) fn menu_hover(&mut self, i: usize) {
        let it = self.menu_items().get(i).copied();
        if let (Some(m), Some(it)) = (self.menu.as_ref(), it) {
            if m.sel != i && self.menu_enabled(it) {
                self.menu.as_mut().unwrap().sel = i;
                self.dirty = true;
            }
        }
    }

    // ---------------------------------------------------------------- drawing

    /// Banner shown at the top while arranging.
    pub(super) fn draw_arrange_banner(&mut self, l: &Lay) {
        let sc = l.sc;
        let msg = self.s.arranging;
        let (tw, th) = self.text_size(msg, 26.0 * sc, true);
        let (pw, ph) = ((tw + 56.0 * sc).round(), (52.0 * sc).round());
        let (x, y) = ((l.w - pw) / 2.0, 38.0 * sc);
        let pk = self.shape(format!("pill:{pw:.0}x{ph:.0}"), || {
            gfx::round_rect(pw as u32, ph as u32, ph / 2.0)
        });
        self.draw_shape(&pk, x, y, pw, ph, 0.96, PANEL_BG);
        self.draw_text(
            msg,
            26.0 * sc,
            true,
            None,
            x + (pw - tw) / 2.0,
            y + (ph - th) / 2.0,
            WHITE,
            1.0,
        );
    }

    pub(super) fn draw_menu(&mut self, l: &Lay) {
        let Some(m) = self.menu.as_ref() else { return };
        let (gi, sel, opened) = (m.game, m.sel, m.opened);
        let Some(g) = self.games.get(gi).cloned() else {
            return;
        };
        let sc = l.sc;
        let s = self.s;
        let acc = self.settings.accent;
        let p = clamp01(opened.elapsed().as_secs_f32() / 0.18);
        if p < 1.0 {
            self.animating = true;
            self.anim_reason = "menu";
        }
        let pe = ease_out(p);

        // Dim the home and slide the panel in from the right.
        fill(&mut self.canvas, 0.0, 0.0, l.w, l.h, BG, 0.55 * pe);
        let w = MENU_W * sc;
        let x0 = l.w - w * pe;
        fill(&mut self.canvas, x0, 0.0, w, l.h, PANEL_BG, 0.97);
        let pad = 48.0 * sc;

        // Header: cover, name, platform and when it was played.
        let (cw, ch) = ((150.0 * sc).round(), (225.0 * sc).round());
        self.card(
            Kind::Cover,
            gi,
            x0 + pad,
            56.0 * sc,
            cw,
            ch,
            12.0 * sc,
            false,
            1.0,
        );
        let tx = x0 + pad + cw + 28.0 * sc;
        let tw = w - (tx - x0) - pad;
        let (_, nh) = self.text_size(&g.name, 40.0 * sc, true);
        self.draw_text(
            &g.name,
            40.0 * sc,
            true,
            Some(tw),
            tx,
            64.0 * sc,
            WHITE,
            1.0,
        );
        let mut meta = platform_label(&g.platform).to_string();
        if g.last_played > 0 {
            let now_s = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            meta = format!("{meta} · {}", i18n::ago(s.lang, now_s - g.last_played));
        }
        self.draw_text(
            &meta,
            24.0 * sc,
            false,
            Some(tw),
            tx,
            64.0 * sc + nh + 14.0 * sc,
            SOFT,
            1.0,
        );
        let sep_y = 56.0 * sc + ch + 36.0 * sc;
        fill(
            &mut self.canvas,
            x0 + pad,
            sep_y,
            w - 2.0 * pad,
            (2.0 * sc).max(1.0),
            (60, 66, 84),
            1.0,
        );

        // Items.
        let fav = self.is_favorite(gi);
        let mut y = sep_y + 28.0 * sc;
        for (i, it) in self.menu_items().into_iter().enumerate() {
            let enabled = self.menu_enabled(it);
            let label = match it {
                MenuItem::Play if self.left_running(&g.id) => s.resume,
                MenuItem::Play => s.play,
                MenuItem::Close if self.closing_game() => s.force_close,
                MenuItem::Close => s.close_game,
                MenuItem::Favorite if fav => s.remove_fav,
                MenuItem::Favorite => s.add_fav,
                MenuItem::Arrange => s.arrange,
                MenuItem::Cover => s.choose_cover,
                MenuItem::Remove => s.remove_lib,
            };
            let rh = if it == MenuItem::Arrange && !enabled {
                86.0
            } else {
                70.0
            } * sc;
            let (rx, rw) = (x0 + pad - 16.0 * sc, w - 2.0 * pad + 32.0 * sc);
            let on = i == sel && !self.mouse_away;
            if on {
                let rk = self.shape(format!("rr:{rw:.0}x{rh:.0}:menu"), || {
                    gfx::round_rect(rw as u32, rh as u32, 14.0 * sc)
                });
                self.draw_shape(&rk, rx, y, rw, rh, 1.0, acc);
            }
            let col = if !enabled { DIM } else { WHITE };
            let (_, th) = self.text_size(label, 30.0 * sc, true);
            let ty = if enabled {
                y + (rh - th) / 2.0
            } else {
                y + 12.0 * sc
            };
            self.draw_text(label, 30.0 * sc, on, None, rx + 30.0 * sc, ty, col, 1.0);
            if !enabled {
                self.draw_text(
                    s.arrange_need,
                    22.0 * sc,
                    false,
                    None,
                    rx + 30.0 * sc,
                    ty + th + 6.0 * sc,
                    DIM,
                    1.0,
                );
            }
            self.hits.push((Hit::MenuItem(i), (rx, y, rw, rh)));
            y += rh + 10.0 * sc;
        }
    }
}

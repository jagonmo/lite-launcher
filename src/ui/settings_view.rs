//! Settings screen: Appearance, Wallpaper, Library, System (Windows), Language, Developer and
//! About.
//! Every change applies immediately and is saved to `settings.json`.

use super::*;
use crate::settings::{self, LangPref};
use crate::wallpaper;

/// Preset accent colors.
pub(super) const PRESETS: [Rgb; 8] = [
    (90, 170, 255),  // blue
    (40, 200, 220),  // cyan
    (70, 200, 120),  // green
    (240, 196, 40),  // yellow
    (255, 150, 70),  // orange
    (240, 84, 84),   // red
    (255, 110, 170), // pink
    (165, 110, 255), // purple
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Section {
    Appearance,
    Wallpaper,
    Library,
    /// What is done to Windows, Steam and the games; there is nothing to choose elsewhere.
    #[cfg_attr(not(windows), allow(dead_code))]
    System,
    Language,
    Developer,
    About,
}

const SECTIONS: &[Section] = &[
    Section::Appearance,
    Section::Wallpaper,
    Section::Library,
    #[cfg(windows)]
    Section::System,
    Section::Language,
    Section::Developer,
    Section::About,
];

const PANEL_BG: Rgb = (18, 20, 28);
const ROW_BG: Rgb = (30, 36, 52);
const OFF: Rgb = (60, 64, 78);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Item {
    Accent,
    Hue,
    BootAnim,
    BootSound,
    NavSounds,
    DevMode,
    Clock,
    Stores,
    CloseSteam,
    ConsoleStart,
    AutoClean,
    Borderless,
    PauseGame,
    WallPick,
    WallSync,
    WallFolder,
    AddGame,
    Lang(LangPref),
}

pub(super) fn items(sec: usize) -> Vec<Item> {
    match SECTIONS[sec] {
        Section::Appearance => vec![
            Item::Accent,
            Item::Hue,
            Item::BootAnim,
            Item::BootSound,
            Item::NavSounds,
            Item::Clock,
            Item::Stores,
        ],
        Section::Wallpaper => vec![Item::WallPick, Item::WallSync, Item::WallFolder],
        Section::Library => vec![Item::AddGame],
        Section::System => vec![
            Item::ConsoleStart,
            Item::AutoClean,
            Item::CloseSteam,
            Item::Borderless,
            Item::PauseGame,
        ],
        Section::Language => vec![
            Item::Lang(LangPref::Auto),
            Item::Lang(LangPref::Es),
            Item::Lang(LangPref::En),
        ],
        Section::Developer => vec![Item::DevMode],
        Section::About => vec![],
    }
}

fn item_h(it: Item) -> f32 {
    match it {
        Item::Accent => 156.0,
        Item::Hue => 126.0,
        Item::Lang(_) => 86.0,
        Item::WallFolder | Item::AddGame => 140.0,
        _ => 98.0,
    }
}

/// Index of the preset color closest (by hue) to the current accent.
fn nearest_preset(c: Rgb) -> usize {
    if let Some(i) = PRESETS.iter().position(|&p| p == c) {
        return i;
    }
    let (h, _, _) = gfx::to_hsv(c);
    let dist = |p: Rgb| {
        let d = (gfx::to_hsv(p).0 - h).abs();
        d.min(360.0 - d)
    };
    (0..PRESETS.len())
        .min_by(|&a, &b| dist(PRESETS[a]).total_cmp(&dist(PRESETS[b])))
        .unwrap_or(0)
}

fn from_hue(h: f32) -> Rgb {
    gfx::hsv(h.rem_euclid(360.0), 0.62, 0.98)
}

impl App {
    fn section_name(&self, k: usize) -> &'static str {
        match SECTIONS[k] {
            Section::Appearance => self.s.appearance,
            Section::Wallpaper => self.s.wallpaper,
            Section::Library => self.s.library,
            Section::System => self.s.sec_system,
            Section::Language => self.s.language,
            Section::Developer => self.s.sec_developer,
            Section::About => self.s.about,
        }
    }

    /// Saves and applies whatever depends on the settings (language, time).
    fn apply_settings(&mut self) {
        // Without store icons, focus cannot stay on one.
        if !self.settings.show_stores && matches!(self.focus, Some(Focus::Store(_))) {
            self.focus = (!self.games.is_empty()).then_some(Focus::Feature);
        }
        if let Err(e) = settings::save(&self.settings) {
            self.set_status(format!("settings.json: {e}"));
        }
        let s = i18n::strings(i18n::resolve(self.settings.language));
        if !std::ptr::eq(s, self.s) {
            self.s = s;
            self.texts.clear();
        }
        self.tick_clock();
        self.dirty = true;
    }

    /// Changes an option's value towards the left (-1) or right (+1).
    /// Returns false if the option is not adjusted with left/right.
    fn adjust(&mut self, it: Item, dir: i32) -> bool {
        match it {
            Item::Accent => {
                self.settings.accent_sync = false;
                let i = nearest_preset(self.settings.accent) as i32;
                let n = (i + dir).clamp(0, PRESETS.len() as i32 - 1) as usize;
                self.settings.accent = PRESETS[n];
            }
            Item::Hue => {
                self.settings.accent_sync = false;
                let (h, _, _) = gfx::to_hsv(self.settings.accent);
                self.settings.accent = from_hue(h + 10.0 * dir as f32);
            }
            Item::BootAnim => self.settings.boot_animation = dir > 0,
            Item::BootSound => self.settings.boot_sound = dir > 0,
            Item::NavSounds => self.settings.nav_sounds = dir > 0,
            Item::DevMode => self.settings.dev_mode = dir > 0,
            Item::Clock => self.settings.clock_24h = dir < 0,
            Item::Stores => self.settings.show_stores = dir > 0,
            Item::CloseSteam => self.settings.close_steam = dir > 0,
            Item::ConsoleStart => self.settings.console_on_start = dir > 0,
            Item::AutoClean => self.settings.auto_clean = dir > 0,
            Item::Borderless => self.settings.borderless = dir > 0,
            Item::PauseGame => self.settings.pause_game = dir > 0,
            Item::WallPick => {
                self.cycle_wallpaper(dir);
                return true;
            }
            Item::WallSync => return self.set_sync(dir > 0),
            Item::WallFolder | Item::AddGame | Item::Lang(_) => return false,
        }
        self.apply_settings();
        true
    }

    /// Moves to the previous/next wallpaper: "" (game art), then the built-in ones and the files.
    fn cycle_wallpaper(&mut self, dir: i32) {
        self.walls = wallpaper::list();
        let mut opts = vec![String::new()];
        opts.extend(self.walls.iter().cloned());
        let cur = opts
            .iter()
            .position(|n| *n == self.settings.wallpaper)
            .unwrap_or(0) as i32;
        let n = opts.len() as i32;
        self.settings.wallpaper = opts[(cur + dir).rem_euclid(n) as usize].clone();
        self.load_wallpaper();
        self.apply_settings();
    }

    fn set_sync(&mut self, on: bool) -> bool {
        self.settings.accent_sync = on;
        if on {
            // Take the color from the current wallpaper right away.
            self.load_wallpaper();
        }
        self.apply_settings();
        true
    }

    /// A button / Enter / click on an option.
    fn activate(&mut self, it: Item) {
        match it {
            Item::Accent => {
                self.settings.accent_sync = false;
                let i = nearest_preset(self.settings.accent);
                self.settings.accent = PRESETS[(i + 1) % PRESETS.len()];
            }
            Item::Hue => {
                self.settings.accent_sync = false;
                let (h, _, _) = gfx::to_hsv(self.settings.accent);
                self.settings.accent = from_hue(h + 30.0);
            }
            Item::BootAnim => self.settings.boot_animation = !self.settings.boot_animation,
            Item::BootSound => self.settings.boot_sound = !self.settings.boot_sound,
            Item::NavSounds => self.settings.nav_sounds = !self.settings.nav_sounds,
            Item::DevMode => self.settings.dev_mode = !self.settings.dev_mode,
            Item::Clock => self.settings.clock_24h = !self.settings.clock_24h,
            Item::Stores => self.settings.show_stores = !self.settings.show_stores,
            Item::CloseSteam => self.settings.close_steam = !self.settings.close_steam,
            Item::ConsoleStart => self.settings.console_on_start = !self.settings.console_on_start,
            Item::AutoClean => self.settings.auto_clean = !self.settings.auto_clean,
            Item::Borderless => self.settings.borderless = !self.settings.borderless,
            Item::PauseGame => self.settings.pause_game = !self.settings.pause_game,
            Item::WallPick => return self.cycle_wallpaper(1),
            Item::WallSync => {
                self.set_sync(!self.settings.accent_sync);
                return;
            }
            Item::WallFolder => {
                open_folder(&wallpaper::dir());
                self.walls = wallpaper::list();
                return;
            }
            Item::AddGame => {
                self.open_browser();
                return;
            }
            Item::Lang(p) => self.settings.language = p,
        }
        self.apply_settings();
    }

    pub(super) fn settings_step(&mut self, d: Dir) {
        let list = items(self.set_sec);
        match (self.set_item, d) {
            (None, Dir::Up) if self.set_sec > 0 => self.set_sec -= 1,
            (None, Dir::Down) if self.set_sec + 1 < SECTIONS.len() => self.set_sec += 1,
            (None, Dir::Right) if !list.is_empty() => self.set_item = Some(0),
            (Some(i), Dir::Up) if i > 0 => self.set_item = Some(i - 1),
            (Some(i), Dir::Down) if i + 1 < list.len() => self.set_item = Some(i + 1),
            (Some(i), Dir::Left | Dir::Right) => {
                let dir = if d == Dir::Right { 1 } else { -1 };
                if !self.adjust(list[i], dir) && d == Dir::Left {
                    self.set_item = None; // options without a value: left goes back to the sections
                }
            }
            _ => return,
        }
        self.dirty = true;
    }

    pub(super) fn settings_confirm(&mut self) {
        let list = items(self.set_sec);
        match self.set_item {
            None if !list.is_empty() => self.set_item = Some(0),
            None => {}
            Some(i) => self.activate(list[i]),
        }
        self.dirty = true;
    }

    pub(super) fn settings_back(&mut self) {
        if self.set_item.is_some() {
            self.set_item = None;
            self.dirty = true;
        } else {
            self.toggle_settings();
        }
    }

    pub(super) fn settings_hover(&mut self, h: Hit) {
        let before = (self.set_sec, self.set_item);
        match h {
            Hit::Section(k) => {
                self.set_sec = k;
                self.set_item = None;
            }
            Hit::Item(i) => self.set_item = Some(i),
            Hit::Swatch(_) => {
                self.set_item = items(self.set_sec).iter().position(|&x| x == Item::Accent)
            }
            Hit::Hue => self.set_item = items(self.set_sec).iter().position(|&x| x == Item::Hue),
            _ => {}
        }
        if before != (self.set_sec, self.set_item) {
            self.dirty = true;
        }
    }

    /// `frac`: horizontal click position inside the area (0..1), for the hue bar.
    pub(super) fn settings_click(&mut self, h: Hit, frac: f32) {
        match h {
            Hit::Section(k) => {
                self.set_sec = k;
                self.set_item = None;
            }
            Hit::Item(i) => {
                self.set_item = Some(i);
                if let Some(&it) = items(self.set_sec).get(i) {
                    self.activate(it);
                }
            }
            Hit::Swatch(k) => {
                self.settings.accent_sync = false;
                self.settings.accent = PRESETS[k.min(PRESETS.len() - 1)];
                self.apply_settings();
            }
            Hit::Hue => {
                self.settings.accent_sync = false;
                self.settings.accent = from_hue(frac.clamp(0.0, 1.0) * 360.0);
                self.apply_settings();
            }
            _ => {}
        }
        self.dirty = true;
    }

    // ------------------------------------------------------------------ drawing

    pub(super) fn draw_settings(&mut self, l: &Lay) {
        let sc = l.sc;
        let s = self.s;
        let acc = self.settings.accent;
        let p = clamp01(self.set_since.elapsed().as_secs_f32() / 0.18);
        if p < 1.0 {
            self.animating = true;
            self.anim_reason = "settings";
        }

        // Panels.
        let nav_w = 380.0 * sc;
        fill(&mut self.canvas, 0.0, 0.0, nav_w, l.h, PANEL_BG, 0.95 * p);
        fill(&mut self.canvas, nav_w, 0.0, l.w - nav_w, l.h, BG, 0.6 * p);
        self.draw_text(
            s.settings,
            40.0 * sc,
            true,
            None,
            48.0 * sc,
            44.0 * sc,
            WHITE,
            p,
        );

        // Sections.
        for k in 0..SECTIONS.len() {
            let (x, y, w, h) = (
                24.0 * sc,
                140.0 * sc + k as f32 * 78.0 * sc,
                nav_w - 48.0 * sc,
                60.0 * sc,
            );
            let on = k == self.set_sec;
            if on {
                let rk = self.shape(format!("rr:{w:.0}x{h:.0}:s"), || {
                    gfx::round_rect(w as u32, h as u32, 14.0 * sc)
                });
                self.draw_shape(&rk, x, y, w, h, p, (36, 40, 54));
                fill(
                    &mut self.canvas,
                    x,
                    y + 10.0 * sc,
                    6.0 * sc,
                    h - 20.0 * sc,
                    acc,
                    p,
                );
                if self.set_item.is_none() && !self.mouse_away {
                    let b = (4.0 * sc).max(2.0);
                    let ring = self.shape(format!("ring:{w:.0}x{h:.0}:s"), || {
                        gfx::round_ring(
                            (w + 2.0 * b) as u32,
                            (h + 2.0 * b) as u32,
                            14.0 * sc + b,
                            b,
                        )
                    });
                    self.draw_shape(&ring, x - b, y - b, w + 2.0 * b, h + 2.0 * b, p, acc);
                }
            }
            let name = self.section_name(k);
            let (_, th) = self.text_size(name, 28.0 * sc, on);
            self.draw_text(
                name,
                28.0 * sc,
                on,
                None,
                x + 32.0 * sc,
                y + (h - th) / 2.0,
                if on { WHITE } else { DIM },
                p,
            );
            self.hits.push((Hit::Section(k), (x, y, w, h)));
        }

        // Section content.
        let x0 = nav_w + 60.0 * sc;
        let row_w = l.w - x0 - 64.0 * sc;
        let title = self.section_name(self.set_sec);
        self.draw_text(title, 44.0 * sc, true, None, x0, 40.0 * sc, WHITE, p);
        let top = 140.0 * sc;
        let mut y = top;

        if SECTIONS[self.set_sec] == Section::About {
            self.draw_about(x0, y, row_w, sc, p);
            return;
        }

        // A list longer than the screen follows the focused row.
        let list = items(self.set_sec);
        let heights: Vec<f32> = list.iter().map(|&it| item_h(it)).collect();
        let bottom = l.h - 110.0 * sc;
        self.set_scroll = scrolled(
            &heights,
            self.set_item,
            self.set_scroll,
            (bottom - top) / sc,
        );
        y -= self.set_scroll * sc;

        // A bar at the side tells that there is more above or below.
        let total: f32 = heights.iter().sum();
        let room = (bottom - top) / sc;
        if total > room {
            let (x, w) = (x0 + row_w + 24.0 * sc, (8.0 * sc).max(3.0));
            let track = bottom - top;
            let thumb = track * room / total;
            let at = top + (track - thumb) * (self.set_scroll / (total - room)).min(1.0);
            fill(&mut self.canvas, x, top, w, track, ROW_BG, 0.9 * p);
            fill(&mut self.canvas, x, at, w, thumb, acc, p);
        }

        for (i, it) in list.into_iter().enumerate() {
            let h = item_h(it) * sc;
            let rh = h - 14.0 * sc;
            if y < top - 1.0 || y + rh > bottom + 1.0 {
                y += h;
                continue;
            }
            let focused = self.set_item == Some(i) && !self.mouse_away;
            let rk = self.shape(format!("rr:{row_w:.0}x{rh:.0}:row"), || {
                gfx::round_rect(row_w as u32, rh as u32, 16.0 * sc)
            });
            self.draw_shape(
                &rk,
                x0,
                y,
                row_w,
                rh,
                p * if focused { 0.95 } else { 0.55 },
                ROW_BG,
            );
            if focused {
                let b = (4.0 * sc).max(2.0);
                let ring = self.shape(format!("ring:{row_w:.0}x{rh:.0}:row"), || {
                    gfx::round_ring(
                        (row_w + 2.0 * b) as u32,
                        (rh + 2.0 * b) as u32,
                        16.0 * sc + b,
                        b,
                    )
                });
                self.draw_shape(&ring, x0 - b, y - b, row_w + 2.0 * b, rh + 2.0 * b, p, acc);
            }
            self.hits.push((Hit::Item(i), (x0, y, row_w, rh)));
            let lx = x0 + 28.0 * sc;
            match it {
                Item::Accent => self.draw_accent_row(lx, y, row_w, sc, p),
                Item::Hue => self.draw_hue_row(lx, y, row_w, sc, p),
                Item::BootAnim
                | Item::BootSound
                | Item::NavSounds
                | Item::DevMode
                | Item::Stores
                | Item::CloseSteam
                | Item::ConsoleStart
                | Item::AutoClean
                | Item::Borderless
                | Item::PauseGame => {
                    let (label, on) = match it {
                        Item::BootAnim => (s.boot_anim, self.settings.boot_animation),
                        Item::BootSound => (s.boot_sound, self.settings.boot_sound),
                        Item::NavSounds => (s.nav_sounds, self.settings.nav_sounds),
                        Item::DevMode => (s.dev_mode, self.settings.dev_mode),
                        Item::CloseSteam => (s.close_steam, self.settings.close_steam),
                        Item::ConsoleStart => (s.console_on_start, self.settings.console_on_start),
                        Item::AutoClean => (s.auto_clean, self.settings.auto_clean),
                        Item::Borderless => (s.borderless, self.settings.borderless),
                        Item::PauseGame => (s.pause_game, self.settings.pause_game),
                        _ => (s.stores, self.settings.show_stores),
                    };
                    let (_, th) = self.text_size(label, 28.0 * sc, false);
                    self.draw_text(
                        label,
                        28.0 * sc,
                        false,
                        None,
                        lx,
                        y + (rh - th) / 2.0,
                        WHITE,
                        p,
                    );
                    self.draw_toggle(x0 + row_w - 28.0 * sc, y + rh / 2.0, on, sc, p);
                }
                Item::WallSync => {
                    let label = s.wall_sync;
                    let (_, th) = self.text_size(label, 28.0 * sc, false);
                    self.draw_text(
                        label,
                        28.0 * sc,
                        false,
                        None,
                        lx,
                        y + (rh - th) / 2.0,
                        WHITE,
                        p,
                    );
                    let on = self.settings.accent_sync;
                    self.draw_toggle(x0 + row_w - 28.0 * sc, y + rh / 2.0, on, sc, p);
                }
                Item::WallPick => {
                    let (_, th) = self.text_size(s.wall_image, 28.0 * sc, false);
                    self.draw_text(
                        s.wall_image,
                        28.0 * sc,
                        false,
                        None,
                        lx,
                        y + (rh - th) / 2.0,
                        WHITE,
                        p,
                    );
                    let cur = &self.settings.wallpaper;
                    let mut label = if cur.is_empty() {
                        s.wall_none.to_string()
                    } else {
                        let es = i18n::resolve(self.settings.language) == i18n::Lang::Es;
                        wallpaper::display_name(cur, es)
                    };
                    if self.wall.as_ref().is_some_and(|w| w.frames.is_some()) {
                        label = format!("{label} · {}", s.animated);
                    }
                    let label = format!("‹  {label}  ›");
                    let (tw, th) = self.text_size(&label, 24.0 * sc, true);
                    let (pw, ph) = ((tw + 48.0 * sc).round(), (52.0 * sc).round());
                    let rx = x0 + row_w - 28.0 * sc - pw;
                    let pk = self.shape(format!("pill:{pw:.0}x{ph:.0}"), || {
                        gfx::round_rect(pw as u32, ph as u32, ph / 2.0)
                    });
                    let py = y + (rh - ph) / 2.0;
                    self.draw_shape(&pk, rx, py, pw, ph, p, acc);
                    self.draw_text(
                        &label,
                        24.0 * sc,
                        true,
                        None,
                        rx + (pw - tw) / 2.0,
                        py + (ph - th) / 2.0,
                        WHITE,
                        p,
                    );
                }
                Item::AddGame => {
                    self.draw_text(
                        s.add_game,
                        28.0 * sc,
                        false,
                        None,
                        lx,
                        y + 22.0 * sc,
                        WHITE,
                        p,
                    );
                    self.draw_text(
                        s.add_hint,
                        22.0 * sc,
                        false,
                        None,
                        lx,
                        y + 64.0 * sc,
                        DIM,
                        p,
                    );
                    self.draw_text(
                        s.drop_hint,
                        22.0 * sc,
                        false,
                        None,
                        lx,
                        y + 94.0 * sc,
                        DIM,
                        p,
                    );
                }
                Item::WallFolder => {
                    self.draw_text(
                        s.wall_folder,
                        28.0 * sc,
                        false,
                        None,
                        lx,
                        y + 22.0 * sc,
                        WHITE,
                        p,
                    );
                    let n = wallpaper::own_count(&self.walls);
                    let hint = format!("{} ({n})", s.wall_hint);
                    self.draw_text(&hint, 22.0 * sc, false, None, lx, y + 64.0 * sc, DIM, p);
                    let path = wallpaper::dir().display().to_string();
                    self.draw_text(&path, 22.0 * sc, false, None, lx, y + 94.0 * sc, DIM, p);
                }
                Item::Clock => {
                    let (_, th) = self.text_size(s.clock, 28.0 * sc, false);
                    self.draw_text(
                        s.clock,
                        28.0 * sc,
                        false,
                        None,
                        lx,
                        y + (rh - th) / 2.0,
                        WHITE,
                        p,
                    );
                    let opts = [
                        ("24 h", self.settings.clock_24h),
                        ("12 h", !self.settings.clock_24h),
                    ];
                    let mut rx = x0 + row_w - 28.0 * sc;
                    for (label, sel) in opts.iter().rev() {
                        let (tw, th) = self.text_size(label, 24.0 * sc, true);
                        let (pw, ph) = ((tw + 48.0 * sc).round(), (52.0 * sc).round());
                        rx -= pw;
                        let pk = self.shape(format!("pill:{pw:.0}x{ph:.0}"), || {
                            gfx::round_rect(pw as u32, ph as u32, ph / 2.0)
                        });
                        let py = y + (rh - ph) / 2.0;
                        self.draw_shape(&pk, rx, py, pw, ph, p, if *sel { acc } else { OFF });
                        self.draw_text(
                            label,
                            24.0 * sc,
                            true,
                            None,
                            rx + (pw - tw) / 2.0,
                            py + (ph - th) / 2.0,
                            WHITE,
                            p,
                        );
                        rx -= 12.0 * sc;
                    }
                }
                Item::Lang(pref) => {
                    let d = 30.0 * sc;
                    let cy = y + rh / 2.0;
                    let sel = self.settings.language == pref;
                    let ring = self.shape(format!("ring:{d:.0}x{d:.0}:radio"), || {
                        gfx::round_ring(d as u32, d as u32, d / 2.0, (3.0 * sc).max(2.0))
                    });
                    self.draw_shape(
                        &ring,
                        lx,
                        cy - d / 2.0,
                        d,
                        d,
                        p,
                        if sel { acc } else { DIM },
                    );
                    if sel {
                        let dd = d * 0.5;
                        let ck = self.shape(format!("circle:{dd:.0}"), || gfx::circle(dd as u32));
                        self.draw_shape(&ck, lx + (d - dd) / 2.0, cy - dd / 2.0, dd, dd, p, acc);
                    }
                    let label = match pref {
                        LangPref::Auto => s.lang_auto,
                        LangPref::Es => "Español",
                        LangPref::En => "English",
                    };
                    let (_, th) = self.text_size(label, 28.0 * sc, sel);
                    self.draw_text(
                        label,
                        28.0 * sc,
                        sel,
                        None,
                        lx + d + 20.0 * sc,
                        cy - th / 2.0,
                        WHITE,
                        p,
                    );
                }
            }
            y += h;
        }
    }

    fn draw_accent_row(&mut self, lx: f32, y: f32, row_w: f32, sc: f32, p: f32) {
        let s = self.s;
        let acc = self.settings.accent;
        self.draw_text(
            s.accent,
            28.0 * sc,
            false,
            None,
            lx,
            y + 20.0 * sc,
            WHITE,
            p,
        );
        let hex = format!("#{:02X}{:02X}{:02X}", acc.0, acc.1, acc.2);
        let (tw, _) = self.text_size(&hex, 24.0 * sc, false);
        self.draw_text(
            &hex,
            24.0 * sc,
            false,
            None,
            lx + row_w - 56.0 * sc - tw,
            y + 22.0 * sc,
            DIM,
            p,
        );
        let d = 54.0 * sc;
        for (k, &c) in PRESETS.iter().enumerate() {
            let x = lx + k as f32 * 74.0 * sc;
            let cy = y + 74.0 * sc;
            let ck = self.shape(format!("circle:{d:.0}"), || gfx::circle(d as u32));
            self.draw_shape(&ck, x, cy, d, d, p, c);
            if c == acc {
                let rd = d + 14.0 * sc;
                let ring = self.shape(format!("ring:{rd:.0}x{rd:.0}:sw"), || {
                    gfx::round_ring(rd as u32, rd as u32, rd / 2.0, (4.0 * sc).max(2.0))
                });
                self.draw_shape(&ring, x - 7.0 * sc, cy - 7.0 * sc, rd, rd, p, WHITE);
            }
            self.hits.push((
                Hit::Swatch(k),
                (x - 6.0 * sc, cy - 6.0 * sc, d + 12.0 * sc, d + 12.0 * sc),
            ));
        }
    }

    fn draw_hue_row(&mut self, lx: f32, y: f32, row_w: f32, sc: f32, p: f32) {
        let s = self.s;
        self.draw_text(
            s.custom_hue,
            28.0 * sc,
            false,
            None,
            lx,
            y + 20.0 * sc,
            WHITE,
            p,
        );
        let (bw, bh) = (
            (row_w - 56.0 * sc).min(600.0 * sc).round(),
            (16.0 * sc).round(),
        );
        let (bx, by) = (lx, y + 76.0 * sc);
        let bk = self.shape(format!("huebar:{bw:.0}x{bh:.0}"), || {
            gfx::hue_bar(bw as u32, bh as u32)
        });
        self.draw_shape(&bk, bx, by, bw, bh, p, WHITE);
        let (h, _, _) = gfx::to_hsv(self.settings.accent);
        let kx = bx + bw * h / 360.0;
        let d = 34.0 * sc;
        let ck = self.shape(format!("circle:{d:.0}"), || gfx::circle(d as u32));
        self.draw_shape(&ck, kx - d / 2.0, by + bh / 2.0 - d / 2.0, d, d, p, WHITE);
        let dd = 22.0 * sc;
        let ik = self.shape(format!("circle:{dd:.0}"), || gfx::circle(dd as u32));
        let acc = self.settings.accent;
        self.draw_shape(&ik, kx - dd / 2.0, by + bh / 2.0 - dd / 2.0, dd, dd, p, acc);
        self.hits
            .push((Hit::Hue, (bx, by - 18.0 * sc, bw, bh + 36.0 * sc)));
    }

    /// Toggle switch; `right`/`cy` = right edge and vertical center.
    pub(super) fn draw_toggle(&mut self, right: f32, cy: f32, on: bool, sc: f32, p: f32) {
        let (w, h) = ((84.0 * sc).round(), (46.0 * sc).round());
        let (x, y) = (right - w, cy - h / 2.0);
        let pk = self.shape(format!("pill:{w:.0}x{h:.0}"), || {
            gfx::round_rect(w as u32, h as u32, h / 2.0)
        });
        let acc = self.settings.accent;
        self.draw_shape(&pk, x, y, w, h, p, if on { acc } else { OFF });
        let d = h - 10.0 * sc;
        let ck = self.shape(format!("circle:{d:.0}"), || gfx::circle(d as u32));
        let kx = if on {
            x + w - d - 5.0 * sc
        } else {
            x + 5.0 * sc
        };
        self.draw_shape(&ck, kx, y + 5.0 * sc, d, d, p, WHITE);
    }

    fn draw_about(&mut self, x: f32, y: f32, w: f32, sc: f32, p: f32) {
        let s = self.s;
        let mut y = y;
        // Feather in the accent color.
        let fs = 120.0 * sc;
        let acc = self.settings.accent;
        let feather = &mut self.icons.feather;
        blit(&mut self.canvas, feather, x, y, fs, fs, p, acc);
        let tx = x + fs + 28.0 * sc;
        self.draw_text(
            "LiteLauncher",
            44.0 * sc,
            true,
            None,
            tx,
            y + 14.0 * sc,
            WHITE,
            p,
        );
        let ver = format!("{} {}", s.version, crate::VERSION);
        self.draw_text(&ver, 26.0 * sc, false, None, tx, y + 74.0 * sc, DIM, p);
        y += fs + 40.0 * sc;
        let (_, th) = self.draw_text(s.about_text, 28.0 * sc, false, Some(w), x, y, SOFT, p);
        y += th + 40.0 * sc;
        self.draw_text(s.config_folder, 26.0 * sc, true, None, x, y, WHITE, p);
        y += 42.0 * sc;
        let dir = crate::platform::config_dir_in_use().display().to_string();
        self.draw_text(&dir, 24.0 * sc, false, Some(w), x, y, DIM, p);
    }
}

/// Opens a folder in the file manager.
fn open_folder(dir: &std::path::Path) {
    #[cfg(windows)]
    {
        let _ = crate::platform::run_program("explorer.exe", &[dir.display().to_string()], None);
    }
    #[cfg(not(windows))]
    {
        let _ = crate::platform::open_uri(&dir.display().to_string());
    }
}

/// The list's scroll that keeps row `item` fully in `room`, moving as little as possible.
/// With no row focused the list is at its start.
fn scrolled(heights: &[f32], item: Option<usize>, scroll: f32, room: f32) -> f32 {
    let Some(i) = item.filter(|&i| i < heights.len()) else {
        return 0.0;
    };
    let top: f32 = heights[..i].iter().sum();
    let end = top + heights[i];
    scroll.max(end - room).min(top).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_preset_color() {
        assert_eq!(nearest_preset((90, 170, 255)), 0);
        assert_eq!(nearest_preset((255, 110, 170)), 6);
        assert_eq!(nearest_preset((0, 255, 0)), 2); // pure green -> green
        assert_eq!(nearest_preset((250, 90, 90)), 5); // almost red -> red
    }

    #[test]
    fn sections() {
        // Every section but the last, About, has something to choose.
        let (about, rest) = SECTIONS.split_last().unwrap();
        assert_eq!(*about, Section::About);
        assert!((0..rest.len()).all(|k| !items(k).is_empty()));
        assert!(items(rest.len()).is_empty());
        assert_eq!(SECTIONS.contains(&Section::System), cfg!(windows));
    }

    #[test]
    fn long_lists_follow_the_focus() {
        let rows = [100.0; 6];
        assert_eq!(scrolled(&rows, None, 200.0, 300.0), 0.0);
        assert_eq!(scrolled(&rows, Some(1), 0.0, 300.0), 0.0);
        assert_eq!(scrolled(&rows, Some(5), 0.0, 300.0), 300.0);
        assert_eq!(scrolled(&rows, Some(4), 300.0, 300.0), 300.0);
        assert_eq!(scrolled(&rows, Some(1), 300.0, 300.0), 100.0);
    }
}

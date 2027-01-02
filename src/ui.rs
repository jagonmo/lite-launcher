//! UI: style C home (featured + recents + per-platform rows), status bar,
//! controller navigation and the logo boot animation.
//!
//! Everything expensive (art, text, rounded shapes, shadows) is drawn once on the CPU and
//! uploaded as a texture; each frame only copies textures. With no animation running, nothing is redrawn.

// Drawing functions take position, size, opacity and color: many parameters is natural here.
#![allow(clippy::too_many_arguments)]

use crate::art::{Kind, Loaded, Loader, Request};
use crate::controls;
use crate::gfx;
use crate::i18n::{self, Strings};
use crate::input::InputKind;
use crate::library::{self, Game};
use crate::settings::Settings;
use crate::sound;
use crate::status::{self, Battery, Link, Net};
use crate::stores::{self, Store};
use crate::text;
use crate::wallpaper::{self, Wall};
use image::RgbaImage;
use sdl2::pixels::PixelFormatEnum;
use sdl2::rect::Rect;
use sdl2::render::{BlendMode, Canvas, Texture, TextureCreator};
use sdl2::video::{Window, WindowContext};
use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use overlay::{window_rect as overlay_rect, FLAG as OVERLAY_FLAG};
pub use volume::{window_rect as volume_rect, FLAG as VOLUME_FLAG};
mod bt_view;
mod effects;
mod file_browser;
mod game_menu;
mod keyboard;
mod overlay;
mod panel;
mod running;
pub use running::{AFTER_GAME_FLAG, CLOSE_DESKTOP_FLAG, CLOSE_STEAM_FLAG};
mod settings_view;
mod splash;
mod touch;
mod volume;
mod wifi_view;

pub type Rgb = (u8, u8, u8);
const BG: Rgb = (10, 12, 18);
const WHITE: Rgb = (240, 243, 250);
const DIM: Rgb = (150, 158, 175);
const SOFT: Rgb = (205, 212, 225);
const PANEL: Rgb = (30, 34, 46);

// Boot animation timestamps (seconds).
const T_LAND: f32 = 1.0; // the logo lands: pulse + chime
const T_LOGO_OUT: f32 = 1.85;
const T_UI: f32 = 2.15; // the UI starts coming in
const T_DONE: f32 = 3.6;
/// The logo's fall runs slower than the rest: its part (up to T_UI) lasts this factor longer.
const BOOT_SLOW: f32 = 1.4;

/// Real time → animation time: slow during the logo's fall, normal afterwards.
fn boot_clock(t: f32) -> f32 {
    if t < T_UI * BOOT_SLOW {
        t / BOOT_SLOW
    } else {
        t - T_UI * (BOOT_SLOW - 1.0)
    }
}

// ------------------------------------------------------------------ textures

/// Custom wallpaper already on the GPU; if animated, the channel brings the next frames.
struct WallState {
    tex: Tex,
    frames: Option<Receiver<(RgbaImage, Duration)>>,
    next: Instant,
}

/// Texture with its size. Destroyed explicitly (`unsafe_textures` feature).
pub struct Tex {
    t: Option<Texture>,
    pub w: u32,
    pub h: u32,
    born: Instant,
}

impl Drop for Tex {
    fn drop(&mut self) {
        if let Some(t) = self.t.take() {
            // SAFETY: App releases every texture before the renderer is destroyed.
            unsafe { t.destroy() };
        }
    }
}

pub fn upload(tc: &TextureCreator<WindowContext>, img: &RgbaImage) -> Option<Tex> {
    let (w, h) = img.dimensions();
    // ABGR8888 on little-endian = bytes R,G,B,A in memory.
    let mut t = tc
        .create_texture_static(PixelFormatEnum::ABGR8888, w, h)
        .ok()?;
    t.update(None, img.as_raw(), (w * 4) as usize).ok()?;
    t.set_blend_mode(BlendMode::Blend);
    Some(Tex {
        t: Some(t),
        w,
        h,
        born: Instant::now(),
    })
}

fn png(bytes: &[u8]) -> RgbaImage {
    image::load_from_memory(bytes)
        .map(|i| i.to_rgba8())
        .unwrap_or_else(|_| RgbaImage::new(1, 1))
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(
        x.round() as i32,
        y.round() as i32,
        w.round().max(1.0) as u32,
        h.round().max(1.0) as u32,
    )
}

fn blit(
    c: &mut Canvas<Window>,
    t: &mut Tex,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    alpha: f32,
    tint: Rgb,
) {
    if alpha <= 0.004 {
        return;
    }
    if let Some(tex) = &mut t.t {
        // Texture states are shared: they are set on every use.
        tex.set_alpha_mod((alpha.clamp(0.0, 1.0) * 255.0) as u8);
        tex.set_color_mod(tint.0, tint.1, tint.2);
        let _ = c.copy(tex, None, rect(x, y, w, h));
    }
}

fn blit_rot(
    c: &mut Canvas<Window>,
    t: &mut Tex,
    cx: f32,
    cy: f32,
    w: f32,
    h: f32,
    deg: f32,
    alpha: f32,
    tint: Rgb,
) {
    if alpha <= 0.004 {
        return;
    }
    if let Some(tex) = &mut t.t {
        tex.set_alpha_mod((alpha.clamp(0.0, 1.0) * 255.0) as u8);
        tex.set_color_mod(tint.0, tint.1, tint.2);
        let _ = c.copy_ex(
            tex,
            None,
            rect(cx - w / 2.0, cy - h / 2.0, w, h),
            deg as f64,
            None,
            false,
            false,
        );
    }
}

fn fill(c: &mut Canvas<Window>, x: f32, y: f32, w: f32, h: f32, col: Rgb, alpha: f32) {
    c.set_blend_mode(BlendMode::Blend);
    c.set_draw_color(sdl2::pixels::Color::RGBA(
        col.0,
        col.1,
        col.2,
        (alpha.clamp(0.0, 1.0) * 255.0) as u8,
    ));
    let _ = c.fill_rect(rect(x, y, w, h));
}

// ------------------------------------------------------------------ animation

fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}
fn ease_out(p: f32) -> f32 {
    1.0 - (1.0 - clamp01(p)).powi(3)
}
fn ease_in(p: f32) -> f32 {
    clamp01(p).powi(3)
}
/// Eased progress of an entrance that starts at `start` and lasts `dur`.
fn intro(t: f32, start: f32, dur: f32) -> f32 {
    ease_out((t - start) / dur)
}
/// Moves `v` towards `target` exponentially (independent of FPS).
fn approach(v: &mut f32, target: f32, dt: f32) -> bool {
    let k = 1.0 - (-dt * 14.0).exp();
    *v += (target - *v) * k;
    if (target - *v).abs() < 0.5 {
        *v = target;
        false
    } else {
        true
    }
}

// ------------------------------------------------------------------ layout

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Focus {
    Feature,
    Side(usize),
    Row(usize, usize),
    /// Store icon in the top bar.
    Store(usize),
}

/// Screen measurements (designed at 1920×1080 and scaled).
#[derive(Clone, Copy)]
struct Lay {
    w: f32,
    h: f32,
    sc: f32,
    m: f32,
    gap: f32,
    feat: (f32, f32, f32, f32),
    side: (f32, f32, f32), // x, w, h (y = feat.y + k·(h+gap))
    rows_y: f32,
    row_h: f32,
    cw: f32,
    ch: f32,
    cgap: f32,
}

impl Lay {
    fn new(w: f32, h: f32, has_side: bool) -> Self {
        let sc = (h / 1080.0).min(w / 1920.0).max(0.3);
        let (m, gap) = (64.0 * sc, 32.0 * sc);
        let (fy, fh) = (130.0 * sc, 420.0 * sc);
        let avail = w - 2.0 * m;
        let (fw, sw) = if has_side {
            let fw = ((avail - gap) * 0.625).round();
            (fw, avail - gap - fw)
        } else {
            (avail, 0.0)
        };
        Lay {
            w,
            h,
            sc,
            m,
            gap,
            feat: (m, fy, fw, fh),
            side: (m + fw + gap, sw, ((fh - gap) / 2.0).floor()),
            rows_y: fy + fh + 50.0 * sc,
            row_h: 430.0 * sc,
            cw: (200.0 * sc).round(),
            ch: (300.0 * sc).round(),
            cgap: 26.0 * sc,
        }
    }
    fn side_y(&self, k: usize) -> f32 {
        self.feat.1 + k as f32 * (self.side.2 + self.gap)
    }
    fn row_label_y(&self, r: usize) -> f32 {
        self.rows_y + r as f32 * self.row_h
    }
    fn cover_y(&self, r: usize) -> f32 {
        self.row_label_y(r) + 60.0 * self.sc
    }
    fn cover_x(&self, i: usize, scroll: f32) -> f32 {
        self.m + i as f32 * (self.cw + self.cgap) - scroll
    }
}

// ------------------------------------------------------------------ app

const BATTERY_EVERY: Duration = Duration::from_secs(3);

/// The horizontal span (0 to 1) of the charging bolt at height `t` (0 to 1).
fn bolt_row(t: f32) -> (f32, f32) {
    if t < 0.55 {
        // Upper stroke: slants to the left and widens into the middle bar.
        let right = if t < 0.4 { 0.9 - 0.5 * t } else { 1.0 };
        ((0.55 - t).max(0.0), right)
    } else {
        // Lower stroke: narrows down to the tip.
        let k = (t - 0.55) / 0.45;
        (0.35 - 0.2 * k, 0.8 - 0.62 * k)
    }
}

/// Row keys that are not platforms (their titles come from the UI strings).
const ROW_MORE_FAVORITES: &str = "\u{1}more-favorites";
const ROW_RECENT: &str = "\u{1}recent";
/// Time without focus before the caches are dropped: short visits elsewhere (the Xbox button's
/// Game Bar, a notification, a store) don't make every cover reload.
const RELEASE_DELAY: Duration = Duration::from_secs(8);
/// Favorites shown in the top area: one large plus a 2×2 grid.
const HERO_FAVORITES: usize = 5;

/// `png` without its empty borders, at a size that scales down cleanly to the top bar.
fn small_mark(bytes: &[u8]) -> RgbaImage {
    const HEIGHT: u32 = 96;
    let full = png(bytes);
    let seen = |(_, _, p): &(u32, u32, &image::Rgba<u8>)| p.0[3] > 8;
    let (mut x0, mut y0, mut x1, mut y1) = (full.width(), full.height(), 0, 0);
    for (x, y, _) in full.enumerate_pixels().filter(seen) {
        (x0, y0) = (x0.min(x), y0.min(y));
        (x1, y1) = (x1.max(x + 1), y1.max(y + 1));
    }
    if x1 <= x0 || y1 <= y0 {
        return full;
    }
    let cut = image::imageops::crop_imm(&full, x0, y0, x1 - x0, y1 - y0).to_image();
    let width = (cut.width() * HEIGHT / cut.height()).max(1);
    image::imageops::resize(&cut, width, HEIGHT, image::imageops::FilterType::Lanczos3)
}

type Cover = (String, Option<std::path::PathBuf>);

/// The per-game menu (X button): Play, add/remove favorite, arrange favorites.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuItem {
    Play,
    /// Close the game left running behind the launcher.
    Close,
    Favorite,
    Arrange,
    /// Pick an image as the cover.
    Cover,
    /// Remove a game or app added by hand (games.json).
    Remove,
}

pub struct GameMenu {
    /// Index into `App::games`.
    game: usize,
    pub(super) sel: usize,
    opened: Instant,
}

/// On-screen buttons (the glyph depends on the device).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Btn {
    Confirm,
    Refresh,
    Back,
    Menu,
    /// View / Select: the quick panel.
    Panel,
    /// X on Xbox, □ on PlayStation, Y on Nintendo: close a store.
    Close,
    /// Left and right: the selected entry has more than one value.
    Adjust,
}

/// Visible screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Home,
    Settings,
    /// Picking a game or app to add (opened from Settings → Library).
    Browser,
}

/// Area that can be pointed at or clicked with the mouse.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Card(Focus),
    Gear,
    Section(usize),
    Item(usize),
    Swatch(usize),
    Hue,
    /// Option in the per-game menu.
    MenuItem(usize),
    /// Row of the quick panel.
    PanelRow(usize),
    /// Page name of the quick panel.
    PanelTab(usize),
    /// Clock and status icons: open the quick panel.
    Status,
    /// Row of the file browser.
    BrowserRow(usize),
    /// Bottom bar button (can be pressed with the mouse or touch screen).
    Foot(Btn),
}

pub struct Icons {
    logo: Tex,
    glow: Tex,
    /// The logo cut to its shape and made small, for the top bar.
    mark: Tex,
    ring: Tex,
    wifi: [Tex; 4],
    wifi_off: Tex,
    wifi_none: Tex,
    ethernet: Tex,
    airplane: Tex,
    bt_on: Tex,
    bt_off: Tex,
    ps_cross: Tex,
    ps_triangle: Tex,
    ps_circle: Tex,
    ps_square: Tex,
    gear: Tex,
}

/// A store's position in the top bar and its icon.
type StoreIcon = (usize, RgbaImage);

pub struct App {
    // Field order = drop order: all textures first, the canvas last.
    arts: HashMap<String, Tex>,
    texts: HashMap<String, Tex>,
    shapes: HashMap<String, Tex>,
    icons: Icons,
    store_tex: Vec<Option<Tex>>,
    wall: Option<WallState>,
    tc: TextureCreator<WindowContext>,
    pub canvas: Canvas<Window>,

    fonts: text::Fonts,
    pub s: &'static Strings,
    pub settings: Settings,
    loader: Loader,
    pending: HashSet<String>,
    /// When to redraw after an image could not be uploaded.
    retry_at: Option<Instant>,
    fallback: HashSet<String>,
    missing: HashSet<String>,
    size: (u32, u32),

    pub games: Vec<Game>,
    recents: Vec<usize>,
    /// Columns of the cards to the right of the large one: 1 (recents) or 2 (favorites grid).
    side_cols: usize,
    /// Indices of the favorite games present in the library, in the user's order.
    favs: Vec<usize>,
    menu: Option<GameMenu>,
    browser: Option<file_browser::Browser>,
    /// Library scan running on a thread, and its result while it can't be applied yet.
    scan_ch: (Sender<Vec<Game>>, Receiver<Vec<Game>>),
    scanning: bool,
    rescan_again: bool,
    pending_games: Option<Vec<Game>>,
    /// When the window lost focus (memory is released `RELEASE_DELAY` later), and whether it was.
    unfocused_at: Option<Instant>,
    released: bool,
    /// Arrange mode: the favorites order before it started (to cancel).
    arranging: Option<Vec<String>>,
    rows: Vec<(String, Vec<usize>)>,
    pub focus: Option<Focus>,
    row_scroll: Vec<f32>,
    row_target: Vec<f32>,
    page_scroll: f32,
    page_target: f32,
    /// The finger currently on the screen.
    touch: Option<touch::Touch>,
    /// The quick panel, when open; its worker starts the first time.
    panel: Option<panel::Panel>,
    controls: controls::State,
    control_ch: (Sender<controls::State>, Receiver<controls::State>),
    control_tx: Option<Sender<controls::Cmd>>,
    /// The Wi-Fi page of the panel, when open, and its worker.
    wifi: Option<wifi_view::WifiPage>,
    wifi_ch: (Sender<crate::wifi::Msg>, Receiver<crate::wifi::Msg>),
    wifi_tx: Option<Sender<crate::wifi::Cmd>>,
    bt: Option<bt_view::BtPage>,
    bt_ch: (Sender<crate::bt::Msg>, Receiver<crate::bt::Msg>),
    bt_tx: Option<Sender<crate::bt::Cmd>>,

    bg_key: Option<String>,
    bg_prev: Option<String>,
    bg_since: Instant,

    pub boot_start: Instant,
    pub time_override: Option<f32>,
    sound_played: bool,
    splash: Option<splash::Splash>,
    overlay: Option<overlay::Overlay>,
    /// The panel shown over a game, while there is one.
    child: Option<overlay::Child>,
    /// Controller buttons received so far.
    pub pad_presses: u32,
    /// The volume level on screen, and the process that shows it over games.
    volume_popup: Option<volume::Popup>,
    volume_child: Option<std::process::Child>,
    /// Set in that process (its scale), with the levels the launcher sends.
    popup_only: Option<f32>,
    popup_ch: volume::Channel,
    /// The game launched last, while it may still be open, and whether its card is shown.
    running: Option<running::Running>,
    over_game: bool,
    button_ch: (
        Sender<crate::buttons::Press>,
        Receiver<crate::buttons::Press>,
    ),
    /// When the screen was switched for a game, until it is restored.
    display_changed: Option<Instant>,
    /// When to clear minimized windows off the screen.
    tidy_at: Option<Instant>,
    /// The startup animation reached its end.
    boot_done: bool,
    /// The boot animation has started for real.
    boot_released: bool,
    /// Started again after a game: no boot animation.
    quick_start: bool,
    /// Leave the main loop: a fresh copy has taken over.
    pub quit: bool,
    audio: Option<sdl2::AudioSubsystem>,
    playing: Option<sdl2::audio::AudioQueue<i16>>,
    /// The device for the navigation ticks, open only while they are in use.
    sfx: Option<sdl2::audio::AudioQueue<i16>>,
    sfx_until: Instant,

    pub net: Net,
    net_rx: Receiver<Net>,
    battery: Option<Battery>,
    clock: String,

    pub status: String,
    pub status_until: Option<Instant>,
    pub dirty: bool,
    pub animating: bool,
    /// What the last animated frame asked for (diagnostics only).
    pub anim_reason: &'static str,
    pub focused: bool,
    /// The mouse moved away from everything: focus is not drawn until arrows or the mouse are used again.
    mouse_away: bool,
    /// Files in the wallpapers folder (re-read when Settings opens).
    walls: Vec<String>,
    last_frame: Instant,
    /// Last device used (decides which buttons are shown).
    pub input: InputKind,
    /// Clickable areas of the last frame (x, y, w, h).
    hits: Vec<(Hit, (f32, f32, f32, f32))>,
    /// Element under the pointer (for hover highlighting).
    hover: Option<Hit>,
    pub screen: Screen,
    stores: Vec<Store>,
    store_run: Vec<bool>,
    /// When the battery is read again, to show the charger soon after it is plugged in.
    battery_at: Instant,
    /// Redraw until then, after coming back from a game.
    redraw_until: Option<Instant>,
    /// Next look for a black screen left by a game, and whether the last one saw it.
    rescue_at: Instant,
    rescue_seen: bool,
    /// Window and screen size of the last attempt to fit the window.
    fitted: Option<((u32, u32), (u32, u32))>,
    /// LiteGame started Steam to launch a game (so it may close it afterwards).
    steam_launched: bool,
    /// The user opened Steam from the store icon: never close it automatically.
    steam_user: bool,
    /// Result of the "is the game over?" check that closes Steam.
    steam_close_ch: (Sender<bool>, Receiver<bool>),
    /// Ids of games whose art has just been downloaded; `None` when the downloads finish.
    art_ch: (Sender<Option<String>>, Receiver<Option<String>>),
    /// Game id and the cover made from the chosen image, if it could be.
    cover_ch: (Sender<Cover>, Receiver<Cover>),
    fetching_art: bool,
    /// Store icons that arrive later (index in `stores`).
    icon_ch: (Sender<StoreIcon>, Receiver<StoreIcon>),
    store_ch: (Sender<Vec<bool>>, Receiver<Vec<bool>>),
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Settings: selected section and focused option (`None` = the section list).
    set_sec: usize,
    set_item: Option<usize>,
    /// How far the settings list is scrolled, in design pixels.
    set_scroll: f32,
    set_since: Instant,
}

impl App {
    pub fn new(
        canvas: Canvas<Window>,
        fonts: text::Fonts,
        s: &'static Strings,
        settings: Settings,
        loader: Loader,
        net_rx: Receiver<Net>,
        audio: Option<sdl2::AudioSubsystem>,
    ) -> Self {
        let tc = canvas.texture_creator();
        let up = |b: &[u8]| upload(&tc, &png(b)).expect("textura");
        let icons = Icons {
            logo: up(include_bytes!("../assets/logo.png")),
            glow: up(include_bytes!("../assets/logo_glow.png")),
            mark: upload(&tc, &small_mark(include_bytes!("../assets/logo.png"))).expect("textura"),
            ring: up(include_bytes!("../assets/ring.png")),
            wifi: [
                up(include_bytes!("../assets/wifi0.png")),
                up(include_bytes!("../assets/wifi1.png")),
                up(include_bytes!("../assets/wifi2.png")),
                up(include_bytes!("../assets/wifi3.png")),
            ],
            wifi_off: up(include_bytes!("../assets/wifi_off.png")),
            wifi_none: up(include_bytes!("../assets/wifi_none.png")),
            ethernet: up(include_bytes!("../assets/ethernet.png")),
            airplane: up(include_bytes!("../assets/airplane.png")),
            bt_on: up(include_bytes!("../assets/bt_on.png")),
            bt_off: up(include_bytes!("../assets/bt_off.png")),
            ps_cross: up(include_bytes!("../assets/ps_cross.png")),
            ps_triangle: up(include_bytes!("../assets/ps_triangle.png")),
            ps_circle: up(include_bytes!("../assets/ps_circle.png")),
            ps_square: up(include_bytes!("../assets/ps_square.png")),
            gear: up(include_bytes!("../assets/gear.png")),
        };
        let clock = status::clock(settings.clock_24h);
        Self {
            arts: HashMap::new(),
            texts: HashMap::new(),
            shapes: HashMap::new(),
            icons,
            store_tex: Vec::new(),
            wall: None,
            tc,
            canvas,
            fonts,
            s,
            settings,
            loader,
            pending: HashSet::new(),
            retry_at: None,
            fallback: HashSet::new(),
            missing: HashSet::new(),
            size: (0, 0),
            games: Vec::new(),
            recents: Vec::new(),
            side_cols: 1,
            favs: Vec::new(),
            menu: None,
            browser: None,
            scan_ch: std::sync::mpsc::channel(),
            scanning: false,
            rescan_again: false,
            pending_games: None,
            unfocused_at: None,
            released: false,
            arranging: None,
            rows: Vec::new(),
            focus: None,
            row_scroll: Vec::new(),
            row_target: Vec::new(),
            page_scroll: 0.0,
            touch: None,
            panel: None,
            controls: Default::default(),
            control_ch: std::sync::mpsc::channel(),
            control_tx: None,
            wifi: None,
            wifi_ch: std::sync::mpsc::channel(),
            wifi_tx: None,
            bt: None,
            bt_ch: std::sync::mpsc::channel(),
            bt_tx: None,
            page_target: 0.0,
            bg_key: None,
            bg_prev: None,
            bg_since: Instant::now(),
            boot_start: Instant::now(),
            time_override: None,
            sound_played: false,
            splash: None,
            overlay: None,
            volume_popup: None,
            volume_child: None,
            popup_only: None,
            popup_ch: std::sync::mpsc::channel(),
            child: None,
            pad_presses: 0,
            running: None,
            over_game: false,
            button_ch: std::sync::mpsc::channel(),
            display_changed: None,
            tidy_at: None,
            boot_done: false,
            boot_released: false,
            quick_start: false,
            quit: false,
            audio,
            playing: None,
            sfx: None,
            sfx_until: Instant::now(),
            net: Net::default(),
            net_rx,
            battery: status::battery(),
            clock,
            status: String::new(),
            status_until: None,
            dirty: true,
            animating: true,
            anim_reason: "inicio",
            focused: true,
            mouse_away: false,
            walls: Vec::new(),
            last_frame: Instant::now(),
            input: InputKind::Keyboard,
            hits: Vec::new(),
            hover: None,
            screen: Screen::Home,
            stores: Vec::new(),
            store_run: Vec::new(),
            battery_at: Instant::now(),
            redraw_until: None,
            rescue_at: Instant::now(),
            rescue_seen: false,
            fitted: None,
            steam_launched: false,
            steam_user: false,
            steam_close_ch: std::sync::mpsc::channel(),
            art_ch: std::sync::mpsc::channel(),
            cover_ch: std::sync::mpsc::channel(),
            fetching_art: false,
            icon_ch: std::sync::mpsc::channel(),
            store_ch: std::sync::mpsc::channel(),
            wake: None,
            set_sec: 0,
            set_item: None,
            set_scroll: 0.0,
            set_since: Instant::now(),
        }
    }

    /// Releases every texture before the renderer is destroyed.
    pub fn shutdown(&mut self) {
        self.store_tex.clear();
        self.wall = None;
        self.arts.clear();
        self.texts.clear();
        self.shapes.clear();
        self.playing = None;
    }

    // ---------------------------------------------------------------- data

    pub fn set_games(&mut self, games: Vec<Game>) {
        let keep = self.focused_game().map(|g| g.id.clone());
        let keep_store = match self.focus {
            Some(Focus::Store(i)) => Some(i),
            _ => None,
        };
        self.games = games;
        self.menu = None;
        let mut played: Vec<usize> = (0..self.games.len())
            .filter(|&i| self.games[i].last_played > 0)
            .collect();
        played.sort_by_key(|&i| std::cmp::Reverse(self.games[i].last_played));
        self.favs = self
            .settings
            .favorites
            .iter()
            .filter_map(|id| self.games.iter().position(|g| &g.id == id))
            .collect();
        let mut special: Vec<(String, Vec<usize>)> = Vec::new();
        if self.favs.is_empty() {
            // Default layout: "Continue playing" + two recents on the right.
            let mut rec = played.clone();
            rec.truncate(3);
            if rec.is_empty() && !self.games.is_empty() {
                rec.push(0); // no history: feature the first one
            }
            self.recents = rec;
            self.side_cols = 1;
        } else {
            // Favorites layout: the first one large, the next four in a 2×2 grid, the rest in a
            // row; then a row with what was played recently.
            self.recents = self.favs.iter().take(HERO_FAVORITES).copied().collect();
            self.side_cols = 2;
            if self.favs.len() > HERO_FAVORITES {
                special.push((
                    ROW_MORE_FAVORITES.to_string(),
                    self.favs[HERO_FAVORITES..].to_vec(),
                ));
            }
            if !played.is_empty() {
                played.truncate(15);
                special.push((ROW_RECENT.to_string(), played));
            }
        }

        let order = |p: &str| match p {
            "Steam" => 0,
            "Xbox" => 1,
            "Epic" => 2,
            "GOG" => 3,
            "EA" => 4,
            "Ubisoft" => 5,
            "Amazon" => 6,
            "GeForce NOW" => 7,
            _ => 8,
        };
        let mut rows: Vec<(String, Vec<usize>)> = Vec::new();
        for (i, g) in self.games.iter().enumerate() {
            match rows.iter_mut().find(|(p, _)| *p == g.platform) {
                Some((_, v)) => v.push(i),
                None => rows.push((g.platform.clone(), vec![i])),
            }
        }
        rows.sort_by(|a, b| order(&a.0).cmp(&order(&b.0)).then(a.0.cmp(&b.0)));
        special.extend(rows);
        self.rows = special;
        self.row_scroll.resize(self.rows.len(), 0.0);
        self.row_target.resize(self.rows.len(), 0.0);

        // Keep the focused game if it still exists.
        self.focus = if self.games.is_empty() {
            None
        } else {
            Some(Focus::Feature)
        };
        if let Some(id) = keep {
            if let Some(f) = self.find_focus(&id) {
                self.focus = Some(f);
            }
        }
        if let Some(i) = keep_store.filter(|&i| i < self.visible_stores()) {
            self.focus = Some(Focus::Store(i));
        }
        self.dirty = true;
        self.fetch_missing_art();
    }

    // ---------------------------------------------------------------- wallpaper

    /// Loads the wallpaper chosen in Settings (or removes it). If the accent is synced, takes it
    /// from the wallpaper.
    pub fn load_wallpaper(&mut self) {
        self.wall = None;
        self.dirty = true;
        let name = self.settings.wallpaper.clone();
        if name.is_empty() {
            return;
        }
        let max = self.canvas.output_size().unwrap_or((1920, 1080));
        let Some(w) = wallpaper::load(&name, max) else {
            self.set_status(i18n::fill(self.s.failed, &name));
            return;
        };
        if self.settings.accent_sync {
            self.sync_accent_from(w.image());
        }
        let Some(tex) = upload(&self.tc, w.image()) else {
            return;
        };
        self.wall = Some(match w {
            Wall::Static(_) => WallState {
                tex,
                frames: None,
                next: Instant::now(),
            },
            Wall::Anim {
                first_delay,
                frames,
                ..
            } => WallState {
                tex,
                frames: Some(frames),
                next: Instant::now() + first_delay,
            },
        });
    }

    fn sync_accent_from(&mut self, img: &RgbaImage) {
        if let Some(c) = wallpaper::accent_from(img) {
            if c != self.settings.accent {
                self.settings.accent = c;
                let _ = crate::settings::save(&self.settings);
            }
        }
    }

    /// When the next frame of the animated wallpaper is due (so the loop wakes up on time).
    pub fn next_wake(&self) -> Option<Instant> {
        // Unfocused: only the pending memory release and a game still starting matter.
        if !self.focused {
            return self
                .unfocused_at
                .filter(|_| !self.released)
                .map(|t| t + RELEASE_DELAY)
                .into_iter()
                .chain(self.splash_wake())
                .chain(self.redraw_wake())
                .chain(self.child_wake())
                .chain(self.rescue_wake())
                .chain(self.tidy_at)
                .chain(self.volume_wake())
                .min();
        }
        let wall = self
            .wall
            .as_ref()
            .and_then(|w| w.frames.as_ref().map(|_| w.next));
        wall.into_iter()
            .chain(self.panel_wake())
            .chain(self.splash_wake())
            .chain(self.retry_at)
            .chain(self.audio_wake())
            .chain(self.overlay_wake())
            .chain(self.running_wake())
            .chain(self.redraw_wake())
            .chain(self.battery.map(|_| self.battery_at))
            .chain(self.tidy_at)
            .chain(self.volume_wake())
            .min()
    }

    /// Advances to the next frame of the animated wallpaper if it is due.
    fn advance_wallpaper(&mut self) {
        if !self.focused {
            return;
        }
        let now = Instant::now();
        let Some(w) = self.wall.as_mut() else { return };
        let Some(rx) = w.frames.as_ref() else { return };
        if now < w.next {
            return;
        }
        match rx.try_recv() {
            Ok((img, d)) => {
                let (iw, ih) = img.dimensions();
                let same = (iw, ih) == (w.tex.w, w.tex.h);
                let ok = same
                    && w.tex
                        .t
                        .as_mut()
                        .is_some_and(|t| t.update(None, img.as_raw(), (iw * 4) as usize).is_ok());
                if !ok {
                    if let Some(t) = upload(&self.tc, &img) {
                        w.tex = t;
                    }
                }
                // If the machine fell behind, do not try to catch up on lost frames.
                w.next = (w.next + d).max(now);
                self.dirty = true;
            }
            // The thread is still decoding: retry right away.
            Err(std::sync::mpsc::TryRecvError::Empty) => w.next = now + Duration::from_millis(5),
            Err(_) => w.frames = None,
        }
    }

    // ---------------------------------------------------------------- stores

    /// Detected stores; `wake` wakes the loop when their state (running/closed) arrives.
    pub fn set_stores(&mut self, stores: Vec<Store>, wake: Option<Arc<dyn Fn() + Send + Sync>>) {
        self.store_tex = stores
            .iter()
            .map(|st| stores::icon(st).and_then(|img| upload(&self.tc, &img)))
            .collect();
        self.store_run = vec![false; stores.len()];
        self.stores = stores;
        self.wake = wake;
        for (i, st) in self.stores.iter().enumerate() {
            if !stores::has_slow_icon(st) {
                continue;
            }
            let (st, tx, wake) = (st.clone(), self.icon_ch.0.clone(), self.wake.clone());
            std::thread::spawn(move || {
                if let Some(img) = stores::slow_icon(&st) {
                    if tx.send((i, img)).is_ok() {
                        if let Some(w) = &wake {
                            w();
                        }
                    }
                }
            });
        }
        self.refresh_stores(&[0]);
        self.dirty = true;
    }

    fn visible_stores(&self) -> usize {
        if self.settings.show_stores {
            self.stores.len()
        } else {
            0
        }
    }

    /// Checks in the background which stores are running, after each given delay (ms).
    pub fn refresh_stores(&self, delays_ms: &[u64]) {
        if self.stores.is_empty() {
            return;
        }
        let list = self.stores.clone();
        let tx = self.store_ch.0.clone();
        let wake = self.wake.clone();
        let delays = delays_ms.to_vec();
        std::thread::spawn(move || {
            for d in delays {
                std::thread::sleep(std::time::Duration::from_millis(d));
                if tx.send(stores::running(&list)).is_err() {
                    return;
                }
                if let Some(w) = &wake {
                    w();
                }
            }
        });
    }

    /// Opens the menu of the focused game (for test screenshots).
    pub fn test_open_menu(&mut self) {
        self.open_menu();
    }

    /// Starts arrange mode (for test screenshots).
    pub fn test_arrange(&mut self) {
        self.start_arrange();
    }

    /// Moves within arrange mode (for tests): one step in each direction given.
    pub fn test_arrange_moves(&mut self, dirs: &str) {
        for c in dirs.chars() {
            let d = match c {
                'L' => Dir::Left,
                'R' => Dir::Right,
                'U' => Dir::Up,
                _ => Dir::Down,
            };
            self.step(d);
        }
    }

    /// Fixes the network/Bluetooth state shown (for test screenshots); real updates are ignored.
    pub fn force_net(&mut self, n: Net) {
        self.net = n;
        self.net_rx = std::sync::mpsc::channel().1;
        self.dirty = true;
    }

    /// Marks a store as running (for test screenshots).
    pub fn set_store_running(&mut self, i: usize, on: bool) {
        if let Some(r) = self.store_run.get_mut(i) {
            *r = on;
        }
        // Ignore any real process check already on its way.
        self.store_ch = std::sync::mpsc::channel();
    }

    fn open_store(&mut self, i: usize) {
        let Some(st) = self.stores.get(i) else { return };
        if st.id == "steam" {
            self.steam_user = true;
        }
        let name = st.name;
        let tpl = if stores::open(st) {
            self.s.opening
        } else {
            self.s.failed
        };
        self.set_status(i18n::fill(tpl, name));
        self.refresh_stores(&[2500, 8000]);
    }

    fn close_store(&mut self, i: usize) {
        if !self.store_run.get(i).copied().unwrap_or(false) {
            return;
        }
        let Some(st) = self.stores.get(i) else { return };
        let name = st.name;
        if st.id == "steam" {
            crate::screen::keep_steam_behind();
        }
        stores::close(st);
        self.set_status(i18n::fill(self.s.closing, name));
        self.refresh_stores(&[1500, 5000, 12000]);
    }

    /// X button (□ / Y on Nintendo), X key or right click: close the focused store.
    pub fn secondary(&mut self) {
        if self.splash.is_some() {
            return;
        }
        if self.reveal_focus() {
            return;
        }
        if self.typing() {
            return self.type_delete();
        }
        if self.screen != Screen::Home || self.arranging.is_some() || self.panel.is_some() {
            return;
        }
        if self.menu.is_some() {
            self.close_menu();
            return;
        }
        match self.focus {
            Some(Focus::Store(i)) => self.close_store(i),
            Some(_) => self.open_menu(),
            None => {}
        }
    }

    /// Right click on a store icon: close it.
    pub fn right_click(&mut self, wx: i32, wy: i32) {
        if self.panel.is_some() {
            return self.close_panel();
        }
        if self.screen != Screen::Home || self.arranging.is_some() {
            return;
        }
        if self.menu.is_some() {
            self.close_menu();
            return;
        }
        match self.hit_at(wx, wy) {
            Some((Hit::Card(Focus::Store(i)), _)) => {
                self.focus = Some(Focus::Store(i));
                self.close_store(i);
            }
            // Right click on a game: its menu.
            Some((Hit::Card(f), _)) => {
                self.focus = Some(f);
                self.open_menu();
            }
            _ => {}
        }
    }

    /// Rescans the libraries on a thread; the result is applied in `poll_background`.
    pub fn rescan(&mut self) {
        if self.scanning {
            self.rescan_again = true;
            return;
        }
        self.scanning = true;
        let tx = self.scan_ch.0.clone();
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            let games = library::scan_all();
            if tx.send(games).is_ok() {
                if let Some(w) = &wake {
                    w();
                }
            }
        });
    }

    /// Rescans right away (startup, and after adding or removing an entry, where the result is
    /// needed at once).
    pub fn rescan_now(&mut self) {
        let games = library::scan_all();
        self.set_games(games);
    }

    fn find_focus(&self, id: &str) -> Option<Focus> {
        let idx = self.games.iter().position(|g| g.id == id)?;
        if self.recents.first() == Some(&idx) {
            return Some(Focus::Feature);
        }
        if let Some(k) = self.recents.iter().skip(1).position(|&i| i == idx) {
            return Some(Focus::Side(k));
        }
        self.rows
            .iter()
            .enumerate()
            .find_map(|(r, (_, v))| v.iter().position(|&i| i == idx).map(|c| Focus::Row(r, c)))
    }

    fn game_at(&self, f: Focus) -> Option<usize> {
        match f {
            Focus::Feature => self.recents.first().copied(),
            Focus::Side(k) => self.recents.get(k + 1).copied(),
            Focus::Row(r, c) => self.rows.get(r).and_then(|(_, v)| v.get(c)).copied(),
            Focus::Store(_) => None,
        }
    }

    pub fn focused_game(&self) -> Option<&Game> {
        self.focus
            .and_then(|f| self.game_at(f))
            .and_then(|i| self.games.get(i))
    }

    fn sides(&self) -> usize {
        self.recents.len().saturating_sub(1)
    }

    pub fn set_status(&mut self, msg: String) {
        self.status = msg;
        self.status_until = Some(Instant::now() + std::time::Duration::from_secs(4));
        self.dirty = true;
    }

    // ---------------------------------------------------------------- navigation

    fn lay(&self) -> Lay {
        Lay::new(
            self.size.0.max(1) as f32,
            self.size.1.max(1) as f32,
            self.sides() > 0,
        )
    }

    /// Column of row `r` closest to the horizontal screen position `x`.
    fn nearest(&self, l: &Lay, r: usize, x: f32) -> usize {
        let n = self.rows.get(r).map_or(0, |(_, v)| v.len());
        let scroll = self.row_target.get(r).copied().unwrap_or(0.0);
        (0..n)
            .min_by(|&a, &b| {
                let da = (l.cover_x(a, scroll) + l.cw / 2.0 - x).abs();
                let db = (l.cover_x(b, scroll) + l.cw / 2.0 - x).abs();
                da.total_cmp(&db)
            })
            .unwrap_or(0)
    }

    /// Card `k` to the right of the large one: (x, y, w, h) before page scroll.
    fn side_rect(&self, l: &Lay, k: usize) -> (f32, f32, f32, f32) {
        let cols = self.side_cols.max(1);
        let (sx, sw, sh) = l.side;
        let w = ((sw - l.gap * (cols - 1) as f32) / cols as f32).floor();
        let (col, row) = (k % cols, k / cols);
        (sx + col as f32 * (w + l.gap), l.side_y(row), w, sh)
    }

    fn home_step(&mut self, d: Dir) {
        let ns = self.visible_stores();
        let Some(f) = self.focus else {
            // Empty library: only the stores are left.
            if ns > 0 {
                self.focus = Some(Focus::Store(0));
                self.dirty = true;
            }
            return;
        };
        if self.arranging.is_some() {
            self.arrange_step(f, d);
            return;
        }
        let l = self.lay();
        if let Some(n) = self.nav_target(&l, f, d) {
            self.focus = Some(n);
            self.follow_focus(&l);
            self.dirty = true;
        }
    }

    /// Where focus goes from `f` when moving in direction `d` (None = stays).
    fn nav_target(&self, l: &Lay, f: Focus, d: Dir) -> Option<Focus> {
        let ns = self.visible_stores();
        let sides = self.sides();
        let cols = self.side_cols.max(1);
        let nrows = self.rows.len();
        let has_games = !self.games.is_empty();
        let feat_cx = l.feat.0 + l.feat.2 / 2.0;
        let side_cx = |k: usize| {
            let (x, _, w, _) = self.side_rect(l, k);
            x + w / 2.0
        };
        match (f, d) {
            (Focus::Store(i), Dir::Left) if i > 0 => Some(Focus::Store(i - 1)),
            (Focus::Store(i), Dir::Right) if i + 1 < ns => Some(Focus::Store(i + 1)),
            (Focus::Store(_), Dir::Down) if has_games => Some(Focus::Feature),
            (Focus::Feature, Dir::Up) if ns > 0 => Some(Focus::Store(0)),
            (Focus::Side(k), Dir::Up) if k < cols && ns > 0 => Some(Focus::Store(ns - 1)),
            (Focus::Feature, Dir::Right) if sides > 0 => Some(Focus::Side(0)),
            (Focus::Feature, Dir::Down) if nrows > 0 => {
                Some(Focus::Row(0, self.nearest(l, 0, feat_cx)))
            }
            (Focus::Side(k), Dir::Down) if k + cols < sides => Some(Focus::Side(k + cols)),
            (Focus::Side(k), Dir::Down) if nrows > 0 => {
                Some(Focus::Row(0, self.nearest(l, 0, side_cx(k))))
            }
            (Focus::Side(k), Dir::Up) if k >= cols => Some(Focus::Side(k - cols)),
            (Focus::Side(k), Dir::Left) if k % cols > 0 => Some(Focus::Side(k - 1)),
            (Focus::Side(_), Dir::Left) => Some(Focus::Feature),
            (Focus::Side(k), Dir::Right) if k % cols + 1 < cols && k + 1 < sides => {
                Some(Focus::Side(k + 1))
            }
            (Focus::Row(r, c), Dir::Left) if c > 0 => Some(Focus::Row(r, c - 1)),
            (Focus::Row(r, c), Dir::Right) if c + 1 < self.rows[r].1.len() => {
                Some(Focus::Row(r, c + 1))
            }
            (Focus::Row(r, c), Dir::Up) | (Focus::Row(r, c), Dir::Down) => {
                let x = l.cover_x(c, self.row_target[r]) + l.cw / 2.0;
                if d == Dir::Down && r + 1 < nrows {
                    Some(Focus::Row(r + 1, self.nearest(l, r + 1, x)))
                } else if d == Dir::Down {
                    None
                } else if r > 0 {
                    Some(Focus::Row(r - 1, self.nearest(l, r - 1, x)))
                } else if sides > 0 && x > l.side.0 {
                    // Closest card in the bottom row of the grid.
                    let last_row = (sides - 1) / cols;
                    (last_row * cols..sides)
                        .min_by(|&a, &b| (side_cx(a) - x).abs().total_cmp(&(side_cx(b) - x).abs()))
                        .map(Focus::Side)
                } else {
                    Some(Focus::Feature)
                }
            }
            _ => None,
        }
    }

    /// Adjusts the scroll targets so the focused item is visible.
    fn follow_focus(&mut self, l: &Lay) {
        match self.focus {
            Some(Focus::Row(r, c)) => {
                let x = l.cover_x(c, self.row_target[r]);
                let max_x = l.w - l.m - l.cw;
                if x < l.m {
                    self.row_target[r] -= l.m - x;
                } else if x > max_x {
                    self.row_target[r] += x - max_x;
                }
                self.row_target[r] = self.row_target[r].max(0.0);
                let top = l.row_label_y(r);
                let bottom = l.cover_y(r) + l.ch + 50.0 * l.sc;
                let view_bottom = l.h - 90.0 * l.sc;
                let mut t = self.page_target;
                if bottom - t > view_bottom {
                    t = bottom - view_bottom;
                }
                if top - t < 110.0 * l.sc {
                    t = top - 110.0 * l.sc;
                }
                self.page_target = t.max(0.0);
            }
            _ => self.page_target = 0.0,
        }
    }

    pub fn set_input(&mut self, k: InputKind) {
        if self.input != k {
            self.input = k;
            self.dirty = true;
        }
    }

    /// Window position of a touch given as fractions of the window.
    pub fn window_point(&self, x: f32, y: f32) -> (i32, i32) {
        let (w, h) = self.canvas.window().size();
        ((x * w as f32) as i32, (y * h as f32) as i32)
    }

    fn to_px(&self, wx: i32, wy: i32) -> (f32, f32) {
        let (ww, wh) = self.canvas.window().size();
        let (ow, oh) = self.size;
        (
            wx as f32 * ow as f32 / ww.max(1) as f32,
            wy as f32 * oh as f32 / wh.max(1) as f32,
        )
    }

    fn hit_at(&self, wx: i32, wy: i32) -> Option<(Hit, (f32, f32, f32, f32))> {
        let (x, y) = self.to_px(wx, wy);
        self.hits
            .iter()
            .rev()
            .find(|(_, (hx, hy, hw, hh))| x >= *hx && x <= hx + hw && y >= *hy && y <= hy + hh)
            .copied()
    }

    /// Pointer over something: highlights it as if it had been chosen with the arrows
    /// (without scrolling the screen, so nothing "jumps" under the mouse).
    pub fn hover(&mut self, wx: i32, wy: i32) {
        let hit = self.hit_at(wx, wy).map(|(h, _)| h);
        if hit != self.hover {
            self.hover = hit;
            self.dirty = true;
        }
        // Moving the mouse away turns the highlight off (with arrows or a controller it stays visible).
        if hit.is_none() != self.mouse_away {
            self.mouse_away = hit.is_none();
            self.dirty = true;
        }
        if self.panel.is_some() {
            if let Some(Hit::PanelRow(i)) = hit {
                self.panel_hover(i);
            }
            return;
        }
        if self.menu.is_some() {
            if let Some(Hit::MenuItem(i)) = hit {
                self.menu_hover(i);
            }
            return;
        }
        match hit {
            Some(Hit::Card(_)) if self.arranging.is_some() => {}
            Some(Hit::Card(f)) if self.screen == Screen::Home && self.focus != Some(f) => {
                self.focus = Some(f);
                self.dirty = true;
            }
            Some(h) if self.screen == Screen::Settings => self.settings_hover(h),
            Some(Hit::BrowserRow(i)) if self.screen == Screen::Browser => self.browser_hover(i),
            _ => {}
        }
    }

    /// Click: focuses; if it was already focused, activates it (opens the game, changes the option…).
    pub fn click(&mut self, wx: i32, wy: i32) {
        if self.splash.is_some() {
            return;
        }
        let hit = self.hit_at(wx, wy);
        if self.panel.is_some() {
            match hit {
                Some((Hit::PanelTab(i), _)) => self.show_tab(i),
                Some((Hit::PanelRow(i), r)) => {
                    let (x, _) = self.to_px(wx, wy);
                    self.panel_click(i, (x - r.0) / r.2.max(1.0));
                }
                Some((Hit::Foot(b), _)) => self.press(b),
                _ => self.close_panel(), // click outside the panel
            }
            return;
        }
        if self.menu.is_some() {
            match hit {
                Some((Hit::MenuItem(i), _)) => {
                    self.menu_hover(i);
                    self.menu_confirm();
                }
                Some((Hit::Foot(b), _)) => self.press(b),
                _ => self.close_menu(), // click outside the panel
            }
            return;
        }
        let Some((hit, r)) = hit else {
            return;
        };
        if self.arranging.is_some() {
            if let Hit::Foot(b) = hit {
                self.press(b);
            }
            return;
        }
        match (self.screen, hit) {
            (_, Hit::Gear) => self.toggle_settings(),
            (Screen::Home, Hit::Status) => self.toggle_panel(),
            (_, Hit::Foot(b)) => self.press(b),
            (Screen::Home, Hit::Card(f)) => {
                if self.focus == Some(f) {
                    self.launch_focused();
                } else {
                    self.focus = Some(f);
                    let l = self.lay();
                    self.follow_focus(&l);
                    self.dirty = true;
                }
            }
            (Screen::Settings, h) => {
                let (x, _) = self.to_px(wx, wy);
                self.settings_click(h, (x - r.0) / r.2.max(1.0));
            }
            (Screen::Browser, Hit::BrowserRow(i)) => {
                self.browser_hover(i);
                self.browser_confirm();
            }
            _ => {}
        }
    }

    pub fn toggle_settings(&mut self) {
        if self.splash.is_some() {
            return;
        }
        if self.arranging.is_some() {
            return;
        }
        if self.typing() {
            return self.type_done();
        }
        self.wifi = None;
        self.bt = None;
        self.panel = None;
        self.menu = None;
        self.screen = match self.screen {
            Screen::Home => {
                self.set_item = None;
                Screen::Settings
            }
            Screen::Settings => Screen::Home,
            Screen::Browser => {
                self.browser = None;
                Screen::Home
            }
        };
        if self.screen == Screen::Settings {
            self.walls = wallpaper::list();
        }
        self.mouse_away = false;
        self.set_since = Instant::now();
        self.dirty = true;
    }

    /// Shows focus hidden by the mouse again. Returns true if it was hidden: that press
    /// only reveals it (so nothing launches that did not look selected).
    fn reveal_focus(&mut self) -> bool {
        if self.mouse_away {
            self.mouse_away = false;
            self.dirty = true;
            return true;
        }
        false
    }

    /// Focus as drawn (none if the mouse moved away).
    fn shown_focus(&self) -> Option<Focus> {
        if self.mouse_away {
            None
        } else {
            self.focus
        }
    }

    /// Action of a bottom bar button pressed with the mouse or a finger.
    fn press(&mut self, b: Btn) {
        self.mouse_away = false;
        match b {
            Btn::Confirm => self.confirm(),
            Btn::Refresh => self.rescan(),
            Btn::Back => self.back(false),
            Btn::Menu => self.toggle_settings(),
            Btn::Panel => self.toggle_panel(),
            Btn::Close => self.secondary(),
            Btn::Adjust => self.step(Dir::Right),
        }
        self.dirty = true;
    }

    /// Y / F5: rescans the games, or what the open page shows.
    pub fn refresh(&mut self) {
        if self.splash.is_some() {
            return;
        }
        if self.bt.is_some() {
            self.bt_refresh();
        } else if self.wifi.is_some() {
            self.wifi_refresh();
        } else {
            self.rescan();
        }
    }

    /// A button / Enter.
    pub fn confirm(&mut self) {
        let before = self.snapshot();
        self.accept();
        self.feedback(before);
    }

    fn accept(&mut self) {
        if self.splash.is_some() || self.reveal_focus() {
            return;
        }
        if self.panel.is_some() {
            return self.panel_confirm();
        }
        if self.menu.is_some() {
            return self.menu_confirm();
        }
        if self.arranging.is_some() {
            return self.finish_arrange(true);
        }
        match self.screen {
            Screen::Home => self.launch_focused(),
            Screen::Settings => self.settings_confirm(),
            Screen::Browser => self.browser_confirm(),
        }
    }

    /// B button / Esc: goes back; on Home, Esc opens Settings.
    pub fn back(&mut self, from_keyboard: bool) {
        if self.close_splash() {
            return;
        }
        if self.bt.is_some() {
            return self.bt_back();
        }
        if self.wifi.is_some() {
            return self.wifi_back();
        }
        if self.panel.is_some() {
            return self.close_panel();
        }
        if self.menu.is_some() {
            return self.close_menu();
        }
        if self.arranging.is_some() {
            return self.finish_arrange(false);
        }
        match self.screen {
            Screen::Settings => self.settings_back(),
            Screen::Browser => self.browser_back(),
            Screen::Home if from_keyboard => self.toggle_settings(),
            Screen::Home => {}
        }
    }

    pub fn step(&mut self, d: Dir) {
        let before = self.snapshot();
        self.navigate(d);
        self.feedback(before);
    }

    fn navigate(&mut self, d: Dir) {
        if self.splash.is_some() || self.reveal_focus() {
            return;
        }
        if self.panel.is_some() {
            return self.panel_step(d);
        }
        if self.menu.is_some() {
            return self.menu_step(d);
        }
        match self.screen {
            Screen::Home => self.home_step(d),
            Screen::Settings => self.settings_step(d),
            Screen::Browser => self.browser_step(d),
        }
    }

    pub fn launch_focused(&mut self) {
        if let Some(Focus::Store(i)) = self.focus {
            self.open_store(i);
            return;
        }
        let Some(g) = self.focused_game().cloned() else {
            return;
        };
        // Already open: go back to it instead of starting it again.
        if self.running.as_ref().is_some_and(|r| r.id == g.id) && self.running_alive() {
            return self.resume_game();
        }
        if cfg!(windows) && g.platform == "Steam" && !crate::platform::steam_active() {
            self.steam_launched = true;
        }
        if self.settings.borderless {
            let size = self.settings.game_resolution.unwrap_or_else(|| {
                let window = self.canvas.window();
                let screen = window.subsystem().display_bounds(0);
                screen.map_or_else(|_| window.size(), |r| r.size())
            });
            crate::borderless::apply(&g.id, size);
        }
        if library::launch(&g) {
            match self.games.iter().position(|x| x.id == g.id) {
                Some(i) => self.game_started(i),
                None => self.set_status(i18n::fill(self.s.launching, &g.name)),
            }
        } else {
            self.set_status(i18n::fill(self.s.failed, &g.name));
        }
    }

    /// Drops what was drawn for a game, so that it is loaded again.
    fn forget_art(&mut self, id: &str) {
        let part = format!(":{id}:");
        self.arts.retain(|k, _| !k.contains(&part));
        self.missing.retain(|k| !k.contains(&part));
        self.fallback.retain(|k| !k.contains(&part));
    }

    /// Makes the chosen image the game's cover, on a thread: images can be large.
    pub(super) fn choose_cover(&mut self, id: String, image: std::path::PathBuf) {
        let tx = self.cover_ch.0.clone();
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            let cover = crate::artfetch::choose(&id, &image, &crate::artfetch::root());
            if tx.send((id, cover)).is_ok() {
                if let Some(w) = &wake {
                    w();
                }
            }
        });
    }

    fn cover_chosen(&mut self, id: &str, cover: Option<std::path::PathBuf>) {
        let root = crate::artfetch::root();
        let Some(g) = self.games.iter_mut().find(|g| g.id == id) else {
            return;
        };
        let text = if let Some(cover) = cover {
            let ours = |p: &std::path::PathBuf| p.starts_with(&root);
            g.art.hero = g.art.hero.take().filter(|p| !ours(p));
            g.art.logo = g.art.logo.take().filter(|p| !ours(p));
            g.art.cover = Some(cover);
            i18n::fill(self.s.cover_set, &g.name)
        } else {
            i18n::fill(self.s.cover_failed, &g.name)
        };
        self.forget_art(id);
        self.set_status(text);
        self.dirty = true;
    }

    /// Downloads the art that games are missing, one game at a time, on a thread.
    fn fetch_missing_art(&mut self) {
        if self.fetching_art {
            return;
        }
        let root = crate::artfetch::root();
        let todo: Vec<(String, String)> = self
            .games
            .iter()
            .filter(|g| crate::artfetch::wanted(g, &root))
            .map(|g| (g.id.clone(), g.name.clone()))
            .collect();
        if todo.is_empty() {
            return;
        }
        self.fetching_art = true;
        let tx = self.art_ch.0.clone();
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            let notify = |m: Option<String>| {
                if tx.send(m).is_ok() {
                    if let Some(w) = &wake {
                        w();
                    }
                }
            };
            for (id, name) in todo {
                if crate::artfetch::fetch(&id, &name, &root) {
                    notify(Some(id));
                }
            }
            notify(None);
        });
    }

    // ---------------------------------------------------------------- focus and memory

    /// A game (or another app) took the foreground: drop every cached texture and give the
    /// memory back to the system, so the game gets it. Everything is rebuilt on return.
    /// The startup animation is still playing. It finishes even without focus: at sign-in
    /// Windows may take the focus away for a moment, which would freeze it halfway.
    /// Keeps the boot animation at its start until it can be seen.
    pub fn hold_boot(&mut self, since_start: Duration) {
        if self.boot_done || self.boot_released {
            return;
        }
        if self.settings.boot_animation
            && !self.quick_start
            && crate::platform::boot_hidden(since_start)
        {
            self.boot_start = Instant::now();
        } else {
            self.boot_released = true;
            if cfg!(windows) {
                crate::buttons::note(&format!(
                    "boot: {} ms, animation {}, app {}, after game {}",
                    since_start.as_millis(),
                    self.settings.boot_animation,
                    crate::platform::is_packaged(),
                    self.quick_start,
                ));
            }
        }
    }

    pub fn booting(&self) -> bool {
        !self.boot_done
    }

    /// A game that changed the resolution can leave the full-screen window at its size,
    /// drawn in a corner of the screen. Fits it to the screen again.
    pub fn fit_screen(&mut self) {
        // A game starting changes the mode itself: toggling full screen then would flicker.
        if self.splash.is_some() {
            return;
        }
        let window = self.canvas.window_mut();
        if window.fullscreen_state() != sdl2::video::FullscreenType::Desktop {
            return;
        }
        let Ok(screen) = window
            .display_index()
            .and_then(|i| window.subsystem().display_bounds(i))
        else {
            return;
        };
        let sizes = (window.size(), screen.size());
        // Each mismatch is tried once, so a system that refuses cannot make this loop.
        if sizes.0 == sizes.1 {
            // It fits: the same mismatch later on is a new one.
            self.fitted = None;
            return;
        }
        if self.fitted == Some(sizes) {
            return;
        }
        self.fitted = Some(sizes);
        let _ = window.set_fullscreen(sdl2::video::FullscreenType::Off);
        let _ = window.set_fullscreen(sdl2::video::FullscreenType::Desktop);
        crate::buttons::note(&format!(
            "window {}x{} on a {}x{} screen: fitted",
            sizes.0 .0, sizes.0 .1, sizes.1 .0, sizes.1 .1
        ));
        self.dirty = true;
    }

    /// The window lost focus: memory is released if it stays unfocused for `RELEASE_DELAY`.
    pub fn focus_lost(&mut self) {
        if self.overlay_open() {
            return;
        }
        self.focused = false;
        self.unfocused_at = Some(Instant::now());
        self.panel = None;
        self.wifi = None;
        self.bt = None;
    }

    /// The graphics device was reset (a game took the screen): every texture is redone.
    pub fn graphics_reset(&mut self) {
        self.arts.clear();
        self.texts.clear();
        self.shapes.clear();
        self.pending.clear();
        self.bg_key = None;
        self.bg_prev = None;
        self.load_wallpaper();
        self.dirty = true;
    }

    fn release_memory(&mut self) {
        self.released = true;
        self.arts.clear();
        self.texts.clear();
        self.shapes.clear();
        self.pending.clear();
        self.bg_key = None;
        self.bg_prev = None;
        self.wall = None; // also stops the animated wallpaper's decoder thread
        crate::platform::trim_memory();
    }

    /// Back in the foreground: reload what `release_memory` dropped and, if LiteGame started
    /// Steam for a game that has ended, close Steam.
    pub fn focus_regained(&mut self) {
        self.focused = true;
        self.unfocused_at = None;
        if self.overlay_open() {
            self.dirty = true;
            return;
        }
        if std::mem::take(&mut self.released) {
            self.load_wallpaper();
        }
        self.dirty = true;
        self.game_over();
        if self.running.is_some() {
            self.tidy_soon();
        }
        self.return_borrowed_shell();
        self.maybe_close_steam();
    }

    /// Back from a Store app that is still open: closes the desktop that was started for it,
    /// and with it the Game Bar, which would answer to the panel's button too.
    #[cfg(windows)]
    fn return_borrowed_shell(&mut self) {
        let playing = self.running.is_some() || self.splash.is_some();
        if !playing && crate::platform::borrowed_shell_settled() {
            crate::buttons::note("back from a store app: closing the desktop");
            self.send_control(crate::controls::Cmd::Tidy);
        }
    }

    #[cfg(not(windows))]
    fn return_borrowed_shell(&mut self) {}

    #[cfg(windows)]
    fn maybe_close_steam(&mut self) {
        if !(self.settings.close_steam && self.steam_launched) || self.steam_user {
            return;
        }
        let tx = self.steam_close_ch.0.clone();
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            // Give Steam a moment to clear RunningAppID after the game exits.
            std::thread::sleep(Duration::from_secs(3));
            let game_over = crate::platform::steam_running_app().is_none();
            if game_over && crate::platform::steam_active() {
                crate::screen::keep_steam_behind();
                crate::platform::open_uri("steam://exit");
            }
            let _ = tx.send(game_over);
            if let Some(w) = &wake {
                w();
            }
        });
    }

    #[cfg(not(windows))]
    fn maybe_close_steam(&mut self) {}

    // ---------------------------------------------------------------- resources

    /// Collects what the threads finished loading and the network state.
    pub fn poll_background(&mut self) {
        self.poll_battery();
        self.rescue_black_screen();
        self.poll_buttons();
        self.poll_controls();
        self.poll_wifi();
        self.poll_bt();
        self.poll_metrics();
        self.poll_splash();
        self.poll_volume();
        self.close_idle_audio();
        self.poll_running();
        if self.focused && self.retry_at.is_some_and(|t| t <= Instant::now()) {
            self.retry_at = None;
            self.dirty = true;
        }
        if !self.focused
            && !self.released
            && self
                .unfocused_at
                .is_some_and(|t| t.elapsed() >= RELEASE_DELAY)
        {
            self.release_memory();
        }
        while let Ok(games) = self.scan_ch.1.try_recv() {
            self.scanning = false;
            self.pending_games = Some(games);
            if std::mem::take(&mut self.rescan_again) {
                self.rescan();
            }
        }
        // Apply a finished scan, but not under an open menu or while arranging favorites.
        if self.menu.is_none() && self.arranging.is_none() {
            if let Some(games) = self.pending_games.take() {
                self.set_games(games);
            }
        }
        self.poll_browser();
        self.advance_wallpaper();
        while let Ok(game_over) = self.steam_close_ch.1.try_recv() {
            if game_over && self.steam_launched {
                self.steam_launched = false;
                self.set_status(i18n::fill(self.s.closing, "Steam"));
                self.refresh_stores(&[2000, 6000]);
            }
        }
        while let Ok(run) = self.store_ch.1.try_recv() {
            if run.len() == self.store_run.len() && run != self.store_run {
                // The last store was closed: the desktop may have been started for it.
                let closed = self.store_run.contains(&true) && !run.contains(&true);
                if closed {
                    self.send_control(crate::controls::Cmd::Tidy);
                }
                self.store_run = run;
                self.dirty = true;
            }
        }
        while let Ok(Loaded { key, img, fallback }) = self.loader.rx.try_recv() {
            self.pending.remove(&key);
            if !self.focused && !self.booting() {
                continue; // memory was released for the game; it is requested again on return
            }
            match img.map(|i| upload(&self.tc, &i)) {
                Some(Some(t)) => {
                    self.arts.insert(key.clone(), t);
                }
                // The graphics device refused it, as happens while a game holds the screen
                // in exclusive mode: not a missing image, ask again shortly.
                Some(None) => {
                    if self.retry_at.is_none() {
                        crate::buttons::note(&format!("image refused: {}", sdl2::get_error()));
                    }
                    self.retry_at = Some(Instant::now() + Duration::from_secs(1));
                    continue;
                }
                None => {
                    self.missing.insert(key.clone());
                }
            }
            if fallback {
                self.fallback.insert(key);
            }
            self.dirty = true;
        }
        while let Ok((id, cover)) = self.cover_ch.1.try_recv() {
            self.cover_chosen(&id, cover);
        }
        while let Ok(msg) = self.art_ch.1.try_recv() {
            let Some(id) = msg else {
                self.fetching_art = false;
                continue;
            };
            // Forget the placeholders drawn for this game and read the new files.
            self.forget_art(&id);
            self.rescan();
        }
        while let Ok((i, img)) = self.icon_ch.1.try_recv() {
            if let Some(slot) = self.store_tex.get_mut(i) {
                *slot = upload(&self.tc, &img);
                self.dirty = true;
            }
        }
        while let Ok(n) = self.net_rx.try_recv() {
            self.net = n;
            self.dirty = true;
        }
    }

    pub fn pending_loads(&self) -> usize {
        self.pending.len()
            + usize::from(self.scanning || self.pending_games.is_some())
            + usize::from(self.browser_loading())
    }

    pub fn wait_one_load(&mut self, timeout: std::time::Duration) {
        if let Ok(l) = self.loader.rx.recv_timeout(timeout) {
            // Feed back into the normal flow.
            self.pending.remove(&l.key);
            if let Some(t) = l.img.and_then(|i| upload(&self.tc, &i)) {
                self.arts.insert(l.key.clone(), t);
            } else {
                self.missing.insert(l.key.clone());
            }
            if l.fallback {
                self.fallback.insert(l.key);
            }
        }
    }

    fn poll_battery(&mut self) {
        if !self.focused || self.battery_at > Instant::now() {
            return;
        }
        self.battery_at = Instant::now() + BATTERY_EVERY;
        let battery = status::battery();
        if battery != self.battery {
            self.battery = battery;
            self.dirty = true;
        }
    }

    pub fn tick_clock(&mut self) {
        self.clock = status::clock(self.settings.clock_24h);
        self.battery = status::battery();
        self.dirty = true;
    }

    /// Requests an art (if not ready, still returns the key so a placeholder is drawn).
    fn art(&mut self, kind: Kind, gi: usize, w: f32, h: f32, radius: f32) -> String {
        let (w, h) = (w.round().max(1.0) as u32, h.round().max(1.0) as u32);
        let g = &self.games[gi];
        let key = format!("{kind:?}:{}:{w}x{h}", g.id);
        if !self.arts.contains_key(&key)
            && !self.pending.contains(&key)
            && !self.missing.contains(&key)
        {
            let a = &g.art;
            let paths = match kind {
                Kind::Cover => a.cover.iter().cloned().collect(),
                Kind::Logo => a.logo.iter().cloned().collect(),
                _ => a.hero.iter().chain(a.cover.iter()).cloned().collect(),
            };
            self.pending.insert(key.clone());
            self.loader.request(Request {
                key: key.clone(),
                kind,
                paths,
                name: g.name.clone(),
                w,
                h,
                radius,
            });
        }
        key
    }

    fn text(&mut self, s: &str, px: f32, bold: bool, wrap: Option<f32>) -> String {
        let key = format!("{s}|{px:.1}|{bold}|{wrap:?}");
        if !self.texts.contains_key(&key) {
            let font = if bold {
                &self.fonts.bold
            } else {
                &self.fonts.regular
            };
            if let Some(r) = text::render(font, s, px, (255, 255, 255), wrap) {
                if let Some(img) = RgbaImage::from_raw(r.w, r.h, r.rgba) {
                    if let Some(t) = upload(&self.tc, &img) {
                        self.texts.insert(key.clone(), t);
                    }
                }
            }
        }
        key
    }

    fn shape(&mut self, key: String, make: impl FnOnce() -> RgbaImage) -> String {
        if !self.shapes.contains_key(&key) {
            if let Some(t) = upload(&self.tc, &make()) {
                self.shapes.insert(key.clone(), t);
            }
        }
        key
    }

    /// Draws an already cached text; returns (width, height).
    fn draw_text(
        &mut self,
        s: &str,
        px: f32,
        bold: bool,
        wrap: Option<f32>,
        x: f32,
        y: f32,
        col: Rgb,
        a: f32,
    ) -> (f32, f32) {
        let k = self.text(s, px, bold, wrap);
        match self.texts.get_mut(&k) {
            Some(t) => {
                blit(&mut self.canvas, t, x, y, t.w as f32, t.h as f32, a, col);
                (t.w as f32, t.h as f32)
            }
            None => (0.0, 0.0),
        }
    }

    fn text_size(&mut self, s: &str, px: f32, bold: bool) -> (f32, f32) {
        let k = self.text(s, px, bold, None);
        self.texts
            .get(&k)
            .map_or((0.0, 0.0), |t| (t.w as f32, t.h as f32))
    }

    fn draw_shape(&mut self, key: &str, x: f32, y: f32, w: f32, h: f32, a: f32, col: Rgb) {
        if let Some(t) = self.shapes.get_mut(key) {
            blit(&mut self.canvas, t, x, y, w, h, a, col);
        }
    }

    /// Battery percentage and icon ending at `x`, centered on `cy`. Returns where they start
    /// (`x` itself on devices without a battery).
    fn draw_battery(&mut self, mut x: f32, cy: f32, sc: f32, p: f32) -> f32 {
        let Some(b) = self.battery else { return x };
        let pct = format!("{}%", b.percent);
        let (tw, th) = self.text_size(&pct, 28.0 * sc, false);
        x -= tw;
        self.draw_text(&pct, 28.0 * sc, false, None, x, cy - th / 2.0, WHITE, p);
        let (bw, bh) = (52.0 * sc, 26.0 * sc);
        x -= bw + 14.0 * sc;
        let body = x;
        let rk = self.shape(format!("batt:{bw:.0}"), || {
            gfx::round_ring(bw as u32, bh as u32, 6.0 * sc, 3.0 * sc)
        });
        self.draw_shape(&rk, x, cy - bh / 2.0, bw, bh, p, WHITE);
        fill(
            &mut self.canvas,
            x + bw,
            cy - 5.0 * sc,
            4.0 * sc,
            10.0 * sc,
            WHITE,
            p,
        );
        let inner = (bw - 12.0 * sc) * b.percent as f32 / 100.0;
        let col = if b.charging {
            (110, 220, 140)
        } else if b.percent <= 15 {
            (255, 110, 100)
        } else {
            WHITE
        };
        fill(
            &mut self.canvas,
            x + 6.0 * sc,
            cy - bh / 2.0 + 6.0 * sc,
            inner.max(2.0),
            bh - 12.0 * sc,
            col,
            p,
        );
        if b.charging {
            // A lightning bolt beside the battery.
            let (w, h) = (16.0 * sc, 30.0 * sc);
            x = body - w - 8.0 * sc;
            let rows = h.round().max(2.0) as u32;
            for row in 0..rows {
                let (from, to) = bolt_row(row as f32 / (rows - 1) as f32);
                fill(
                    &mut self.canvas,
                    x + from * w,
                    cy - h / 2.0 + row as f32 * h / rows as f32,
                    (to - from) * w,
                    (h / rows as f32).ceil(),
                    (110, 220, 140),
                    p,
                );
            }
        }
        x
    }

    fn glyph_label(&self, b: Btn) -> &'static str {
        match (self.input, b) {
            (InputKind::Keyboard, Btn::Confirm) => "Enter",
            (InputKind::Keyboard, Btn::Refresh) => "F5",
            (InputKind::Keyboard, Btn::Back | Btn::Menu) => "Esc",
            (InputKind::Nintendo, Btn::Confirm) => "B",
            (InputKind::Nintendo, Btn::Refresh) => "X",
            (InputKind::Nintendo, Btn::Back) => "A",
            (InputKind::Nintendo, Btn::Menu) => "+",
            (_, Btn::Confirm) => "A",
            (_, Btn::Refresh) => "Y",
            (_, Btn::Back) => "B",
            (_, Btn::Menu) => "",
            (InputKind::Keyboard, Btn::Panel) => "Tab",
            (InputKind::Nintendo, Btn::Panel) => "−",
            (_, Btn::Panel) => "",
            (InputKind::Keyboard, Btn::Close) => "X",
            (InputKind::Nintendo, Btn::Close) => "Y",
            (_, Btn::Close) => "X",
            (_, Btn::Adjust) => "‹ ›",
        }
    }

    /// Width the glyph of a button with diameter `d` will take.
    fn glyph_width(&mut self, b: Btn, d: f32) -> f32 {
        if self.input == InputKind::Keyboard {
            let (tw, _) = self.text_size(self.glyph_label(b), d * 0.5, true);
            tw + d * 0.6
        } else {
            d
        }
    }

    /// Draws the button glyph as on the controller in use.
    /// `light`: on the accent button (white background instead of gray).
    fn glyph(&mut self, b: Btn, x: f32, y: f32, d: f32, a: f32, light: bool) -> f32 {
        let acc = self.settings.accent;
        let bg = if light { WHITE } else { (60, 66, 80) };
        let neutral = if light { acc } else { WHITE };
        let w = self.glyph_width(b, d);
        if self.input == InputKind::Keyboard {
            let label = self.glyph_label(b);
            let kk = self.shape(format!("key:{w:.0}x{d:.0}"), || {
                gfx::round_rect(w as u32, d as u32, d * 0.28)
            });
            self.draw_shape(&kk, x, y, w, d, a, bg);
            let (tw, th) = self.text_size(label, d * 0.5, true);
            self.draw_text(
                label,
                d * 0.5,
                true,
                None,
                x + (w - tw) / 2.0,
                y + (d - th) / 2.0,
                neutral,
                a,
            );
            return w;
        }
        let ck = self.shape(format!("circle:{d:.0}"), || gfx::circle(d as u32));
        self.draw_shape(&ck, x, y, d, d, a, bg);
        if b == Btn::Adjust {
            let (tw, th) = self.text_size("‹ ›", d * 0.7, true);
            let (tx, ty) = (x + (w - tw) / 2.0, y + (d - th) / 2.0);
            self.draw_text("‹ ›", d * 0.7, true, None, tx, ty, neutral, a);
            return w;
        }
        // Menu button (≡) on Xbox, PlayStation and others: three lines.
        if b == Btn::Menu && self.input != InputKind::Nintendo {
            let (lw, lh) = (d * 0.44, (d * 0.07).max(1.5));
            for k in 0..3 {
                let ly = y + d * 0.32 + k as f32 * d * 0.16;
                fill(&mut self.canvas, x + (d - lw) / 2.0, ly, lw, lh, neutral, a);
            }
            return w;
        }
        // View / Select: two overlapping windows.
        if b == Btn::Panel && self.input != InputKind::Nintendo {
            let (bw, bh, o) = (d * 0.30, d * 0.24, d * 0.11);
            let t = (d * 0.06).max(1.5);
            let (cx, cy) = (x + (d - bw - o) / 2.0, y + (d - bh - o) / 2.0);
            for (ox, oy) in [(cx, cy), (cx + o, cy + o)] {
                fill(&mut self.canvas, ox, oy, bw, t, neutral, a);
                fill(&mut self.canvas, ox, oy + bh - t, bw, t, neutral, a);
                fill(&mut self.canvas, ox, oy, t, bh, neutral, a);
                fill(&mut self.canvas, ox + bw - t, oy, t, bh, neutral, a);
            }
            return w;
        }
        if self.input == InputKind::PlayStation {
            let (icon, col) = match b {
                Btn::Confirm => (&mut self.icons.ps_cross, (110, 160, 235)),
                Btn::Refresh => (&mut self.icons.ps_triangle, (60, 200, 160)),
                Btn::Back | Btn::Menu => (&mut self.icons.ps_circle, (235, 100, 100)),
                Btn::Close => (&mut self.icons.ps_square, (215, 130, 200)),
                Btn::Panel | Btn::Adjust => return w, // drawn above
            };
            let i = d * 0.13;
            blit(
                &mut self.canvas,
                icon,
                x + i,
                y + i,
                d - 2.0 * i,
                d - 2.0 * i,
                a,
                col,
            );
            return w;
        }
        let col = match (self.input, b) {
            (InputKind::Xbox, Btn::Confirm) => (107, 196, 72),
            (InputKind::Xbox, Btn::Refresh) => (240, 196, 40),
            (InputKind::Xbox, Btn::Back) => (232, 84, 72),
            (InputKind::Xbox, Btn::Close) => (70, 140, 235),
            _ => neutral,
        };
        let label = self.glyph_label(b);
        let (tw, th) = self.text_size(label, d * 0.58, true);
        self.draw_text(
            label,
            d * 0.58,
            true,
            None,
            x + (d - tw) / 2.0,
            y + (d - th) / 2.0,
            col,
            a,
        );
        w
    }

    /// Shadow + (art or placeholder) + selection border. Returns whether the art is a fallback.
    fn card(
        &mut self,
        kind: Kind,
        gi: usize,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        sel: bool,
        a: f32,
    ) -> bool {
        let sc = self.lay().sc;
        let blur = 18.0 * sc;
        let sk = self.shape(format!("shadow:{w:.0}x{h:.0}"), || {
            gfx::shadow(w as u32, h as u32, radius, blur, 0.55)
        });
        self.draw_shape(
            &sk,
            x - blur,
            y - blur + 8.0 * sc,
            w + 2.0 * blur,
            h + 2.0 * blur,
            a,
            (255, 255, 255),
        );
        let key = self.art(kind, gi, w, h, radius);
        let now = Instant::now();
        let mut drawn = false;
        if let Some(t) = self.arts.get_mut(&key) {
            let fade = clamp01(now.duration_since(t.born).as_secs_f32() / 0.25);
            if fade < 1.0 {
                self.animating = true;
                self.anim_reason = "art fade";
            }
            blit(&mut self.canvas, t, x, y, w, h, a * fade, (255, 255, 255));
            drawn = fade >= 1.0;
        }
        if !drawn {
            let pk = self.shape(format!("rr:{w:.0}x{h:.0}"), || {
                gfx::round_rect(w as u32, h as u32, radius)
            });
            let fade = self.arts.get(&key).map_or(0.0, |t| {
                clamp01(now.duration_since(t.born).as_secs_f32() / 0.25)
            });
            self.draw_shape(&pk, x, y, w, h, a * (1.0 - fade) * 0.9, PANEL);
            if let Some(t) = self.arts.get_mut(&key) {
                blit(&mut self.canvas, t, x, y, w, h, a * fade, (255, 255, 255));
            }
        }
        if sel {
            let b = (6.0 * sc).max(2.0);
            let acc = self.settings.accent;
            let rk = self.shape(format!("ring:{w:.0}x{h:.0}"), || {
                gfx::round_ring((w + 2.0 * b) as u32, (h + 2.0 * b) as u32, radius + b, b)
            });
            self.draw_shape(&rk, x - b, y - b, w + 2.0 * b, h + 2.0 * b, a, acc);
        }
        self.fallback.contains(&key)
    }

    // ---------------------------------------------------------------- drawing

    pub fn render(&mut self) {
        let (w, h) = self.canvas.output_size().unwrap_or((1280, 720));
        if (w, h) != self.size {
            self.size = (w, h);
            self.texts.clear();
            self.shapes.clear();
        }
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        self.animating = false;
        self.anim_reason = "";
        self.hits.clear();

        let mut l = self.lay();
        if self.popup_only.is_some() {
            self.canvas
                .set_draw_color(sdl2::pixels::Color::RGB(BG.0, BG.1, BG.2));
            self.canvas.clear();
            self.draw_volume(&l);
            self.canvas.present();
            return;
        }
        if let Some(o) = &self.overlay {
            // Over a game there is only the panel, sized as on the full screen.
            l.sc = o.sc;
            self.canvas
                .set_draw_color(sdl2::pixels::Color::RGB(BG.0, BG.1, BG.2));
            self.canvas.clear();
            self.draw_panel(&l);
            self.canvas.present();
            return;
        }
        let sc = l.sc;
        let t = self
            .time_override
            .unwrap_or_else(|| self.boot_start.elapsed().as_secs_f32());
        let boot = self.settings.boot_animation && !self.quick_start;
        let t = if boot { boot_clock(t) } else { t };
        // Without the boot animation the UI comes in right away (with its staggered entrance).
        let ui_t = if boot { t } else { t + T_UI - 0.05 };
        if ui_t < T_DONE {
            self.animating = true;
            self.anim_reason = "boot";
        } else {
            self.boot_done = true;
        }
        if boot && self.settings.boot_sound && !self.sound_played && t >= T_LAND {
            self.sound_played = true;
            if let (Some(audio), Some(wav)) = (&self.audio, sound::parse_wav(sound::CHIME)) {
                self.playing = sound::play(audio, &wav);
            }
        }

        // Smooth scrolling.
        for r in 0..self.rows.len() {
            if approach(&mut self.row_scroll[r], self.row_target[r], dt) {
                self.animating = true;
                self.anim_reason = "row scroll";
            }
        }
        if approach(&mut self.page_scroll, self.page_target, dt) {
            self.animating = true;
            self.anim_reason = "page scroll";
        }

        self.canvas.set_blend_mode(BlendMode::Blend);
        self.canvas
            .set_draw_color(sdl2::pixels::Color::RGB(BG.0, BG.1, BG.2));
        self.canvas.clear();

        // 1) Blurred background of the focused game, cross-faded on change.
        let bg_a = intro(ui_t, T_LOGO_OUT, 0.8);
        if let Some(w) = self.wall.as_mut() {
            // Custom wallpaper: covers the screen cropping the excess, without distortion.
            let k = (l.w / w.tex.w as f32).max(l.h / w.tex.h as f32);
            let (ww, wh) = (w.tex.w as f32 * k, w.tex.h as f32 * k);
            blit(
                &mut self.canvas,
                &mut w.tex,
                (l.w - ww) / 2.0,
                (l.h - wh) / 2.0,
                ww,
                wh,
                bg_a,
                (255, 255, 255),
            );
        } else if let Some(gi) = self.focus.and_then(|f| self.game_at(f)) {
            let key = self.art(Kind::Background, gi, 128.0, 72.0, 0.0);
            if self.bg_key.as_ref() != Some(&key) && self.arts.contains_key(&key) {
                self.bg_prev = self.bg_key.replace(key);
                self.bg_since = now;
            }
        }
        let cross = clamp01(now.duration_since(self.bg_since).as_secs_f32() / 0.35);
        let game_bg = self.wall.is_none();
        if cross < 1.0 && game_bg {
            self.animating = true;
            self.anim_reason = "background";
        }
        if let Some(k) = self.bg_prev.clone().filter(|_| game_bg) {
            if let Some(tx) = self.arts.get_mut(&k) {
                blit(
                    &mut self.canvas,
                    tx,
                    0.0,
                    0.0,
                    l.w,
                    l.h,
                    bg_a * (1.0 - cross),
                    (255, 255, 255),
                );
            }
        }
        if let Some(k) = self.bg_key.clone().filter(|_| game_bg) {
            if let Some(tx) = self.arts.get_mut(&k) {
                blit(
                    &mut self.canvas,
                    tx,
                    0.0,
                    0.0,
                    l.w,
                    l.h,
                    bg_a * cross,
                    (255, 255, 255),
                );
            }
        }
        let acc = self.settings.accent;
        let tint = (
            (BG.0 as f32 * 0.82 + acc.0 as f32 * 0.18) as u8,
            (BG.1 as f32 * 0.82 + acc.1 as f32 * 0.18) as u8,
            (BG.2 as f32 * 0.82 + acc.2 as f32 * 0.18) as u8,
        );
        // Veil so text is readable; lighter over a custom wallpaper so it shows.
        let veil = if self.wall.is_some() { 0.5 } else { 0.78 };
        fill(&mut self.canvas, 0.0, 0.0, l.w, l.h, tint, veil * bg_a);

        // 2) Content (scrolled vertically).
        if self.games.is_empty() {
            let a = intro(ui_t, T_UI, 0.5);
            let msg = self.s.empty;
            let (tw, th) = self.text_size(msg, 30.0 * sc, false);
            self.draw_text(
                msg,
                30.0 * sc,
                false,
                None,
                (l.w - tw) / 2.0,
                (l.h - th) / 2.0,
                DIM,
                a,
            );
        } else {
            if self.screen == Screen::Home {
                self.draw_home(&l, ui_t);
            }
        }

        // 3) Bottom gradient so the buttons are readable.
        let fh = 150.0 * sc;
        let gk = self.shape("fade".into(), || {
            RgbaImage::from_fn(1, 128, |_, y| {
                image::Rgba([255, 255, 255, ((y as f32 / 127.0).powf(1.6) * 235.0) as u8])
            })
        });
        let fade_a = intro(ui_t, T_UI, 0.5);
        self.draw_shape(&gk, 0.0, l.h - fh, l.w, fh, fade_a, BG);

        // Top gradient: when the page scrolls, content passes under the bar.
        let cover_a = clamp01(self.page_scroll / (60.0 * sc));
        if cover_a > 0.0 {
            let th = 200.0 * sc;
            let tk = self.shape("topfade".into(), || {
                RgbaImage::from_fn(1, 128, |_, y| {
                    let t = 1.0 - (y as f32 / 127.0);
                    image::Rgba([255, 255, 255, ((t * 1.6).min(1.0).powf(1.2) * 245.0) as u8])
                })
            });
            self.draw_shape(&tk, 0.0, 0.0, l.w, th, cover_a, tint);
        }

        // 4) Top bar, buttons and notice (or the Settings screen on top).
        if self.screen == Screen::Settings {
            self.draw_settings(&l);
        } else if self.screen == Screen::Browser {
            self.draw_browser(&l);
        } else if self.arranging.is_some() {
            self.draw_arrange_banner(&l);
        } else {
            self.draw_topbar(&l, ui_t);
        }
        if self.screen == Screen::Home {
            self.draw_menu(&l);
            self.draw_panel(&l);
        }
        self.draw_footer(&l, ui_t);

        // 5) Boot logo on top of everything.
        if self.settings.boot_animation && !self.quick_start && t < T_UI + 0.2 {
            self.draw_boot(&l, t);
        }
        self.draw_splash(&l);
        self.draw_volume(&l);
        self.canvas.present();
    }

    fn draw_home(&mut self, l: &Lay, ui_t: f32) {
        let sc = l.sc;
        let ps = self.page_scroll;
        let s = self.s;
        let lang = s.lang;
        let now_s = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        // Featured card.
        if let Some(&gi) = self.recents.first() {
            let p = intro(ui_t, 2.2, 0.6);
            let (x, y, w, h) = l.feat;
            let y = y - ps + 50.0 * sc * (1.0 - p);
            let sel = self.shown_focus() == Some(Focus::Feature);
            self.card(Kind::Feature, gi, x, y, w, h, 22.0 * sc, sel, p);
            let g = self.games[gi].clone();
            let tag = if !self.favs.is_empty() {
                s.favorites.to_uppercase()
            } else if g.last_played > 0 {
                s.continue_playing.to_string()
            } else {
                s.featured.to_string()
            };
            self.draw_text(
                &tag,
                24.0 * sc,
                true,
                None,
                x + 44.0 * sc,
                y + 40.0 * sc,
                SOFT,
                p,
            );
            // Logo if there is one; otherwise the name.
            let (lw, lh) = (w * 0.5, h * 0.36);
            let lk = self.art(Kind::Logo, gi, lw, lh, 0.0);
            let mut ty = y + 84.0 * sc;
            let logo = self.arts.get(&lk).map(|t| (t.w as f32, t.h as f32));
            if let Some((tw, th)) = logo {
                if let Some(t) = self.arts.get_mut(&lk) {
                    blit(
                        &mut self.canvas,
                        t,
                        x + 44.0 * sc,
                        ty,
                        tw,
                        th,
                        p,
                        (255, 255, 255),
                    );
                }
                ty += th + 18.0 * sc;
            } else {
                // A long name takes a smaller size, or it would run under the button.
                let px = [76.0, 62.0, 50.0]
                    .into_iter()
                    .find(|px| {
                        let k = self.text(&g.name, px * sc, true, Some(w * 0.55));
                        self.texts.get(&k).map_or(true, |t| t.h as f32 <= h * 0.4)
                    })
                    .unwrap_or(50.0);
                let (_, th) = self.draw_text(
                    &g.name,
                    px * sc,
                    true,
                    Some(w * 0.55),
                    x + 44.0 * sc,
                    ty,
                    WHITE,
                    p,
                );
                ty += th + 10.0 * sc;
            }
            let running = self.left_running(&g.id);
            let play = if running { s.resume } else { s.play };
            let meta = if running {
                format!("{}  ·  {}", platform_label(&g.platform), s.running)
            } else if g.last_played > 0 {
                format!(
                    "{}  ·  {}",
                    platform_label(&g.platform),
                    i18n::ago(lang, now_s - g.last_played)
                )
            } else {
                platform_label(&g.platform).to_string()
            };
            self.draw_text(&meta, 28.0 * sc, false, None, x + 44.0 * sc, ty, SOFT, p);
            // Play button (with the glyph of the controller in use).
            let bh = 72.0 * sc;
            let d = 40.0 * sc;
            let gw = self.glyph_width(Btn::Confirm, d);
            let (jw, jh) = self.text_size(play, 36.0 * sc, true);
            let bw = (18.0 * sc + gw + 16.0 * sc + jw + 34.0 * sc).round();
            let (bx, by) = (x + 44.0 * sc, y + h - bh - 44.0 * sc);
            let pk = self.shape(format!("pill:{bw:.0}x{bh:.0}"), || {
                gfx::round_rect(bw as u32, bh as u32, bh / 2.0)
            });
            let acc = self.settings.accent;
            self.draw_shape(&pk, bx, by, bw, bh, p, acc);
            self.glyph(
                Btn::Confirm,
                bx + 18.0 * sc,
                by + (bh - d) / 2.0,
                d,
                p,
                true,
            );
            self.draw_text(
                play,
                36.0 * sc,
                true,
                None,
                bx + 18.0 * sc + gw + 16.0 * sc,
                by + (bh - jh) / 2.0,
                WHITE,
                p,
            );
            self.hits.push((Hit::Card(Focus::Feature), (x, y, w, h)));
        }

        // Recents on the right.
        // Smaller title on the 2×2 favorites grid.
        let name_px = if self.side_cols > 1 { 28.0 } else { 36.0 } * sc;
        for k in 0..self.sides() {
            let gi = self.recents[k + 1];
            let p = intro(ui_t, 2.35 + 0.09 * k as f32, 0.55);
            let (x, y, w, h) = self.side_rect(l, k);
            let x = x + 80.0 * sc * (1.0 - p);
            let y = y - ps;
            let sel = self.shown_focus() == Some(Focus::Side(k));
            self.card(Kind::Side, gi, x, y, w, h, 18.0 * sc, sel, p);
            self.hits.push((Hit::Card(Focus::Side(k)), (x, y, w, h)));
            let g = self.games[gi].clone();
            if g.last_played > 0 {
                let when = i18n::ago(lang, now_s - g.last_played);
                self.draw_text(
                    &when,
                    22.0 * sc,
                    false,
                    None,
                    x + 28.0 * sc,
                    y + 22.0 * sc,
                    SOFT,
                    p,
                );
            }
            let (_, nh) = self.text_size(&g.name, name_px, true);
            self.draw_text(
                &g.name,
                name_px,
                true,
                Some(w - 56.0 * sc),
                x + 28.0 * sc,
                y + h - nh - 26.0 * sc,
                WHITE,
                p,
            );
        }

        // Per-platform rows.
        let rows = self.rows.clone();
        for (r, (label, items)) in rows.iter().enumerate() {
            let ly = l.row_label_y(r) - ps;
            if ly > l.h || ly + l.row_h < 0.0 {
                continue;
            }
            let pl = intro(ui_t, 2.55 + 0.1 * r as f32, 0.4);
            let title = match label.as_str() {
                ROW_MORE_FAVORITES => s.more_favorites,
                ROW_RECENT => s.recent,
                other => platform_label(other),
            };
            self.draw_text(
                title,
                32.0 * sc,
                true,
                None,
                l.m - 20.0 * sc * (1.0 - pl),
                ly,
                WHITE,
                pl,
            );
            let cy = l.cover_y(r) - ps;
            let scroll = self.row_scroll[r];
            let mut sel_draw = None;
            for (c, &gi) in items.iter().enumerate() {
                let x = l.cover_x(c, scroll);
                if x > l.w || x + l.cw < 0.0 {
                    continue;
                }
                self.hits
                    .push((Hit::Card(Focus::Row(r, c)), (x, cy, l.cw, l.ch)));
                if self.shown_focus() == Some(Focus::Row(r, c)) {
                    sel_draw = Some((c, gi, x));
                    continue; // drawn last, on top
                }
                let p = intro(ui_t, 2.6 + 0.1 * r as f32 + 0.045 * c.min(10) as f32, 0.45);
                let y = cy + 50.0 * sc * (1.0 - p);
                let fb = self.card(Kind::Cover, gi, x, y, l.cw, l.ch, 14.0 * sc, false, p);
                if fb {
                    self.cover_title(gi, x, y, l.cw, l.ch, p, sc);
                }
            }
            if let Some((c, gi, x)) = sel_draw {
                let p = intro(ui_t, 2.6 + 0.1 * r as f32 + 0.045 * c.min(10) as f32, 0.45);
                let k = 1.06;
                let (w, h) = (l.cw * k, l.ch * k);
                let (x, y) = (
                    x - (w - l.cw) / 2.0,
                    cy - (h - l.ch) / 2.0 + 50.0 * sc * (1.0 - p),
                );
                let fb = self.card(Kind::Cover, gi, x, y, w, h, 15.0 * sc, true, p);
                if fb {
                    self.cover_title(gi, x, y, w, h, p, sc); // the name is already inside
                } else {
                    let name = self.games[gi].name.clone();
                    self.draw_text(
                        &name,
                        24.0 * sc,
                        true,
                        Some(l.cw * 1.6),
                        x,
                        y + h + 14.0 * sc,
                        WHITE,
                        p,
                    );
                }
            }
        }
    }

    /// Name over a generated cover (when there is no art).
    fn cover_title(&mut self, gi: usize, x: f32, y: f32, w: f32, h: f32, a: f32, sc: f32) {
        let name = self.games[gi].name.clone();
        let wrap = w - 28.0 * sc;
        let k = self.text(&name, 26.0 * sc, true, Some(wrap));
        if let Some(t) = self.texts.get_mut(&k) {
            let th = (t.h as f32).min(h * 0.6);
            blit(
                &mut self.canvas,
                t,
                x + 14.0 * sc,
                y + h - th - 18.0 * sc,
                t.w as f32,
                t.h as f32,
                a,
                WHITE,
            );
        }
    }

    fn draw_topbar(&mut self, l: &Lay, ui_t: f32) {
        let sc = l.sc;
        let p = intro(ui_t, T_UI, 0.45);
        let dy = -18.0 * sc * (1.0 - p);
        let mark = &mut self.icons.mark;
        let (mark_h, ratio) = (48.0 * sc, mark.w as f32 / mark.h as f32);
        let title_w = mark_h * ratio;
        let top = 64.0 * sc + dy - mark_h / 2.0;
        blit(&mut self.canvas, mark, l.m, top, title_w, mark_h, p, WHITE);
        self.draw_stores(l.m + title_w + 44.0 * sc, 64.0 * sc + dy, sc, p);

        // Right to left: battery %, battery, Wi-Fi, Bluetooth, clock.
        let mut x = l.w - l.m;
        let cy = 64.0 * sc + dy; // center line
        x = self.draw_battery(x, cy, sc, p);
        let ic = 34.0 * sc;
        // Network: cable, Wi-Fi bars, Wi-Fi without a network, Wi-Fi off or airplane mode.
        let net_icon = match self.net.link {
            Link::Ethernet => Some(&mut self.icons.ethernet),
            Link::Wifi(bars) => Some(&mut self.icons.wifi[bars.min(3) as usize]),
            Link::WifiDisconnected => Some(&mut self.icons.wifi_none),
            Link::WifiOff => Some(&mut self.icons.wifi_off),
            Link::Airplane => Some(&mut self.icons.airplane),
            Link::Unknown => None, // no network adapter: no icon
        };
        if let Some(t) = net_icon {
            x -= ic + 18.0 * sc;
            blit(&mut self.canvas, t, x, cy - ic / 2.0, ic, ic, p, WHITE);
        }
        // In airplane mode Bluetooth is part of the airplane icon unless it was turned back on.
        let bt = match (self.net.link, self.net.bt) {
            (Link::Airplane, Some(false)) => None,
            (_, bt) => bt,
        };
        if let Some(on) = bt {
            x -= ic + 10.0 * sc;
            let t = if on {
                &mut self.icons.bt_on
            } else {
                &mut self.icons.bt_off
            };
            blit(&mut self.canvas, t, x, cy - ic / 2.0, ic, ic, p, WHITE);
        }
        let clock = self.clock.clone();
        let (tw, th) = self.text_size(&clock, 28.0 * sc, false);
        x -= tw + 22.0 * sc;
        self.draw_text(&clock, 28.0 * sc, false, None, x, cy - th / 2.0, WHITE, p);
        // Tapping the clock or the status icons opens the quick panel.
        self.hits
            .push((Hit::Status, (x, cy - 34.0 * sc, l.w - l.m - x, 68.0 * sc)));
        // Settings gear (mouse click; with a controller: Menu button).
        let gs = 36.0 * sc;
        x -= gs + 26.0 * sc;
        let lit = self.hover == Some(Hit::Gear);
        let col = if lit { self.settings.accent } else { SOFT };
        let gear = &mut self.icons.gear;
        blit(&mut self.canvas, gear, x, cy - gs / 2.0, gs, gs, p, col);
        let pad = 12.0 * sc;
        self.hits.push((
            Hit::Gear,
            (x - pad, cy - gs / 2.0 - pad, gs + 2.0 * pad, gs + 2.0 * pad),
        ));
    }

    /// Small store icons next to the title; a dot below if the store is running.
    fn draw_stores(&mut self, x0: f32, cy: f32, sc: f32, p: f32) {
        let n = self.visible_stores();
        let sz = 44.0 * sc;
        let gap = 18.0 * sc;
        let acc = self.settings.accent;
        for i in 0..n {
            let x = x0 + i as f32 * (sz + gap);
            let y = cy - sz / 2.0;
            let sel = self.shown_focus() == Some(Focus::Store(i));
            if sel {
                let b = 5.0 * sc;
                let ring = self.shape(format!("sring:{sz:.0}"), || {
                    gfx::round_ring(
                        (sz + 2.0 * b) as u32,
                        (sz + 2.0 * b) as u32,
                        14.0 * sc,
                        3.0 * sc,
                    )
                });
                self.draw_shape(&ring, x - b, y - b, sz + 2.0 * b, sz + 2.0 * b, p, acc);
            }
            let a = if sel { p } else { p * 0.82 };
            if let Some(Some(t)) = self.store_tex.get_mut(i) {
                let pad = 3.0 * sc;
                blit(
                    &mut self.canvas,
                    t,
                    x + pad,
                    y + pad,
                    sz - 2.0 * pad,
                    sz - 2.0 * pad,
                    a,
                    WHITE,
                );
            } else {
                // No installed icon: box with the initial.
                let bk = self.shape(format!("sbox:{sz:.0}"), || {
                    gfx::round_rect(sz as u32, sz as u32, 11.0 * sc)
                });
                self.draw_shape(&bk, x, y, sz, sz, a, PANEL);
                let ini = self.stores[i].initial();
                let (tw, th) = self.text_size(&ini, 24.0 * sc, true);
                self.draw_text(
                    &ini,
                    24.0 * sc,
                    true,
                    None,
                    x + (sz - tw) / 2.0,
                    y + (sz - th) / 2.0,
                    if sel { WHITE } else { SOFT },
                    a,
                );
            }
            if self.store_run.get(i).copied().unwrap_or(false) {
                let d = 7.0 * sc;
                let dk = self.shape(format!("circle:{d:.0}"), || gfx::circle(d as u32));
                self.draw_shape(&dk, x + (sz - d) / 2.0, y + sz + 7.0 * sc, d, d, p, acc);
            }
            let pad = 8.0 * sc;
            self.hits.push((
                Hit::Card(Focus::Store(i)),
                (x - pad, y - pad, sz + 2.0 * pad, sz + 2.0 * pad),
            ));
        }
        if let Some(Focus::Store(i)) = self.focus {
            // Name of the focused store, to the right of the icons.
            let name = self.stores.get(i).map(|st| st.name).unwrap_or("");
            let (_, th) = self.text_size(name, 24.0 * sc, false);
            let x = x0 + n as f32 * (sz + gap) + 4.0 * sc;
            self.draw_text(name, 24.0 * sc, false, None, x, cy - th / 2.0, SOFT, p);
        }
    }

    fn draw_footer(&mut self, l: &Lay, ui_t: f32) {
        let sc = l.sc;
        let p = intro(ui_t, 3.05, 0.4);
        let y = l.h - 60.0 * sc;
        let s = self.s;
        let mut x = l.w - l.m;
        let d = 38.0 * sc;
        let mut items: Vec<(Btn, &str)> = match self.screen {
            Screen::Home if self.menu.is_some() || self.panel.is_some() => {
                vec![(Btn::Confirm, s.select), (Btn::Back, s.close)]
            }
            Screen::Home if self.arranging.is_some() => {
                vec![(Btn::Confirm, s.place), (Btn::Back, s.cancel)]
            }
            Screen::Home => match self.focus {
                Some(Focus::Store(i)) => {
                    let mut v = vec![(Btn::Confirm, s.open)];
                    if self.store_run.get(i).copied().unwrap_or(false) {
                        v.push((Btn::Close, s.close));
                    }
                    v.push((Btn::Menu, s.settings));
                    v
                }
                _ => vec![
                    (
                        Btn::Confirm,
                        if self
                            .focused_game()
                            .is_some_and(|g| self.left_running(&g.id))
                        {
                            s.resume
                        } else {
                            s.play
                        },
                    ),
                    (Btn::Close, s.options),
                    (Btn::Refresh, s.refresh),
                    (Btn::Panel, s.quick_panel),
                    (Btn::Menu, s.settings),
                ],
            },
            Screen::Settings => vec![(Btn::Confirm, s.change), (Btn::Back, s.back)],
            Screen::Browser => vec![
                (Btn::Confirm, self.browser_confirm_label()),
                (Btn::Back, s.back),
            ],
        };
        if let Some(label) = self.panel_adjust_label() {
            items.push((Btn::Adjust, label));
        }
        // With keyboard/mouse or touch screen, each action is a button that can be pressed.
        let pressable = self.input == InputKind::Keyboard;
        let pad = 14.0 * sc;
        for (btn, label) in items {
            let (tw, th) = self.text_size(label, 26.0 * sc, false);
            let gw = self.glyph_width(btn, d);
            let bw = gw + 12.0 * sc + tw;
            if pressable {
                x -= pad;
                let (rx, ry, rw, rh) = (x - bw - pad, y - 8.0 * sc, bw + 2.0 * pad, d + 16.0 * sc);
                let hov = self.hover == Some(Hit::Foot(btn));
                let pk = self.shape(format!("pill:{rw:.0}x{rh:.0}"), || {
                    gfx::round_rect(rw as u32, rh as u32, rh / 2.0)
                });
                let (col, a) = if hov {
                    (self.settings.accent, 0.9)
                } else {
                    ((44, 50, 68), 0.75)
                };
                self.draw_shape(&pk, rx, ry, rw, rh, p * a, col);
                self.hits.push((Hit::Foot(btn), (rx, ry, rw, rh)));
            }
            let lc = if pressable { WHITE } else { DIM };
            x -= tw;
            self.draw_text(label, 26.0 * sc, false, None, x, y + (d - th) / 2.0, lc, p);
            x -= gw + 12.0 * sc;
            self.glyph(btn, x, y, d, p, false);
            x -= if pressable {
                pad + 14.0 * sc
            } else {
                34.0 * sc
            };
        }
        if !self.status.is_empty() {
            let msg = self.status.clone();
            let (_, th) = self.text_size(&msg, 26.0 * sc, true);
            self.draw_text(
                &msg,
                26.0 * sc,
                true,
                None,
                l.m,
                y + (d - th) / 2.0,
                WHITE,
                1.0,
            );
        }
    }

    fn draw_boot(&mut self, l: &Lay, t: f32) {
        let sc = l.sc;
        let acc = self.settings.accent;
        let (cx, cy) = (l.w / 2.0, l.h * 0.41);
        let out = ease_in((t - T_LOGO_OUT) / 0.4);
        if out >= 1.0 {
            return;
        }
        // Swaying fall.
        let pf = clamp01(t / 1.15);
        let fall = ease_out(pf);
        let sway = (1.0 - pf).powf(1.3);
        let dx = 80.0 * sc * (2.0 * PI * 1.1 * pf).sin() * sway;
        let rot = 18.0 * (2.0 * PI * 1.1 * pf).cos() * sway;
        let fy = cy - 300.0 * sc * (1.0 - fall) - 40.0 * sc * out;
        let a = clamp01(pf * 3.0) * (1.0 - out);
        let size = 310.0 * sc;
        // Glow and ripple when it lands (the pulse).
        let glow = (PI * clamp01((t - 0.95) / 0.9)).sin() * 0.55 * (1.0 - out);
        let gs = size * 1.6;
        blit(
            &mut self.canvas,
            &mut self.icons.glow,
            cx + dx - gs / 2.0,
            fy - gs / 2.0,
            gs,
            gs,
            glow,
            acc,
        );
        let pr = clamp01((t - T_LAND) / 0.8);
        if pr > 0.0 && pr < 1.0 {
            let r = (110.0 + 210.0 * ease_out(pr)) * sc;
            blit(
                &mut self.canvas,
                &mut self.icons.ring,
                cx - r,
                cy - r,
                2.0 * r,
                2.0 * r,
                0.47 * (1.0 - pr) * (1.0 - out),
                acc,
            );
        }
        blit_rot(
            &mut self.canvas,
            &mut self.icons.logo,
            cx + dx,
            fy,
            size,
            size,
            rot,
            a,
            (255, 255, 255),
        );
        // Name.
        let pw = ease_out((t - 1.05) / 0.45);
        let name = "LiteGame";
        let (tw, _) = self.text_size(name, 46.0 * sc, true);
        let ty = cy + 150.0 * sc + 14.0 * sc * (1.0 - pw) - 40.0 * sc * out;
        self.draw_text(
            name,
            46.0 * sc,
            true,
            None,
            (l.w - tw) / 2.0,
            ty,
            WHITE,
            pw * (1.0 - out),
        );
    }
}

/// Platform name shown in row titles.
fn platform_label(p: &str) -> &str {
    match p {
        "Epic" => "Epic Games",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bolt_rows_stay_inside() {
        for i in 0..=30 {
            let (from, to) = bolt_row(i as f32 / 30.0);
            assert!(from >= 0.0 && to <= 1.0 && from < to, "row {i}");
        }
    }

    #[test]
    fn layout_fits_common_screens() {
        for (w, h) in [
            (1920.0, 1080.0),
            (1920.0, 1200.0),
            (1280.0, 800.0),
            (2560.0, 1440.0),
        ] {
            let l = Lay::new(w, h, true);
            let right = l.side.0 + l.side.1;
            assert!(right <= w - l.m + 1.0, "{w}x{h}: overflows ({right})");
            assert!(l.feat.2 > l.side.1);
            assert!(
                l.cover_y(0) + l.ch < h,
                "{w}x{h}: the first row does not fit"
            );
        }
    }

    #[test]
    fn approach_converges() {
        let mut v = 0.0;
        let mut frames = 0;
        while approach(&mut v, 100.0, 1.0 / 60.0) {
            frames += 1;
            assert!(frames < 120);
        }
        assert_eq!(v, 100.0);
    }
}

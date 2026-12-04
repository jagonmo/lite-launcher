//! Interfaz: inicio estilo C (destacado + recientes + filas por plataforma), barra de
//! estado, navegación con control y animación de arranque con la pluma.
//!
//! Todo lo costoso (arte, texto, formas redondeadas, sombras) se dibuja una vez en CPU y se
//! sube como textura; cada cuadro solo copia texturas. Sin animaciones en curso no se redibuja.

// Las funciones de dibujo reciben posición, tamaño, opacidad y color: muchos parámetros es lo natural.
#![allow(clippy::too_many_arguments)]

use crate::art::{Kind, Loaded, Loader, Request};
use crate::gfx;
use crate::i18n::{self, Strings};
use crate::input::InputKind;
use crate::library::{self, Game};
use crate::settings::Settings;
use crate::sound;
use crate::status::{self, Battery, Net};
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

mod settings_view;

pub type Rgb = (u8, u8, u8);
const BG: Rgb = (10, 12, 18);
const WHITE: Rgb = (240, 243, 250);
const DIM: Rgb = (150, 158, 175);
const SOFT: Rgb = (205, 212, 225);
const PANEL: Rgb = (30, 34, 46);

// Momentos de la animación de arranque (segundos).
const T_LAND: f32 = 1.0; // la pluma se posa: latido + sonido
const T_LOGO_OUT: f32 = 1.85;
const T_UI: f32 = 2.15; // empieza a entrar la interfaz
const T_DONE: f32 = 3.6;
/// La pluma va más despacio que el resto: su parte (hasta T_UI) dura este factor más.
const BOOT_SLOW: f32 = 1.4;

/// Tiempo real → tiempo de la animación: lento durante la pluma, normal después.
fn boot_clock(t: f32) -> f32 {
    if t < T_UI * BOOT_SLOW {
        t / BOOT_SLOW
    } else {
        t - T_UI * (BOOT_SLOW - 1.0)
    }
}

// ------------------------------------------------------------------ texturas

/// Fondo de pantalla propio ya en la GPU; si es animado, el canal trae los cuadros siguientes.
struct WallState {
    tex: Tex,
    frames: Option<Receiver<(RgbaImage, Duration)>>,
    next: Instant,
}

/// Textura con su tamaño. Se destruye explícitamente (feature `unsafe_textures`).
pub struct Tex {
    t: Option<Texture>,
    pub w: u32,
    pub h: u32,
    born: Instant,
}

impl Drop for Tex {
    fn drop(&mut self) {
        if let Some(t) = self.t.take() {
            // SAFETY: App suelta todas las texturas antes de destruir el renderer.
            unsafe { t.destroy() };
        }
    }
}

pub fn upload(tc: &TextureCreator<WindowContext>, img: &RgbaImage) -> Option<Tex> {
    let (w, h) = img.dimensions();
    // ABGR8888 en little-endian = bytes R,G,B,A en memoria.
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
        // Los estados de textura son compartidos: se fijan en cada uso.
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

// ------------------------------------------------------------------ animación

fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}
fn ease_out(p: f32) -> f32 {
    1.0 - (1.0 - clamp01(p)).powi(3)
}
fn ease_in(p: f32) -> f32 {
    clamp01(p).powi(3)
}
/// Progreso suavizado de una entrada que empieza en `start` y dura `dur`.
fn intro(t: f32, start: f32, dur: f32) -> f32 {
    ease_out((t - start) / dur)
}
/// Acerca `v` a `target` de forma exponencial (independiente de los FPS).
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

// ------------------------------------------------------------------ disposición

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
    /// Ícono de tienda en la barra superior.
    Store(usize),
}

/// Medidas de pantalla (diseño pensado a 1920×1080 y escalado).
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

/// Botones que aparecen en pantalla (el glifo depende del dispositivo).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Btn {
    Confirm,
    Refresh,
    Back,
    Menu,
    /// X en Xbox, □ en PlayStation, Y en Nintendo: cerrar una tienda.
    Close,
}

/// Pantalla visible.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Home,
    Settings,
}

/// Zona que se puede señalar o pulsar con el ratón.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Card(Focus),
    Gear,
    Section(usize),
    Item(usize),
    Swatch(usize),
    Hue,
    /// Botón de la barra inferior (con ratón o pantalla táctil se puede pulsar).
    Foot(Btn),
}

pub struct Icons {
    feather: Tex,
    glow: Tex,
    ring: Tex,
    wifi: [Tex; 4],
    wifi_off: Tex,
    bt_on: Tex,
    bt_off: Tex,
    ps_cross: Tex,
    ps_triangle: Tex,
    ps_circle: Tex,
    ps_square: Tex,
    gear: Tex,
}

pub struct App {
    // Orden de campos = orden de destrucción: primero todas las texturas, al final el canvas.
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
    fallback: HashSet<String>,
    missing: HashSet<String>,
    size: (u32, u32),

    pub games: Vec<Game>,
    recents: Vec<usize>,
    rows: Vec<(String, Vec<usize>)>,
    pub focus: Option<Focus>,
    row_scroll: Vec<f32>,
    row_target: Vec<f32>,
    page_scroll: f32,
    page_target: f32,

    bg_key: Option<String>,
    bg_prev: Option<String>,
    bg_since: Instant,

    pub boot_start: Instant,
    pub time_override: Option<f32>,
    sound_played: bool,
    audio: Option<sdl2::AudioSubsystem>,
    playing: Option<sdl2::audio::AudioQueue<i16>>,

    pub net: Net,
    net_rx: Receiver<Net>,
    battery: Option<Battery>,
    clock: String,

    pub status: String,
    pub status_until: Option<Instant>,
    pub dirty: bool,
    pub animating: bool,
    /// Qué pidió el último cuadro animado (solo para diagnóstico).
    pub anim_reason: &'static str,
    pub focused: bool,
    /// El ratón se apartó de todo: no se dibuja el foco hasta volver a usar flechas o el ratón.
    mouse_away: bool,
    /// Archivos de la carpeta de fondos (se relee al abrir Ajustes).
    walls: Vec<String>,
    last_frame: Instant,
    /// Dispositivo usado por última vez (define los botones que se muestran).
    pub input: InputKind,
    /// Zonas clicables del último cuadro (x, y, w, h).
    hits: Vec<(Hit, (f32, f32, f32, f32))>,
    /// Elemento bajo el puntero (solo para iluminar el engrane).
    hover: Option<Hit>,
    pub screen: Screen,
    stores: Vec<Store>,
    store_run: Vec<bool>,
    store_ch: (Sender<Vec<bool>>, Receiver<Vec<bool>>),
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Ajustes: sección elegida y opción enfocada (`None` = la lista de secciones).
    set_sec: usize,
    set_item: Option<usize>,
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
            feather: up(include_bytes!("../assets/feather.png")),
            glow: up(include_bytes!("../assets/feather_glow.png")),
            ring: up(include_bytes!("../assets/ring.png")),
            wifi: [
                up(include_bytes!("../assets/wifi0.png")),
                up(include_bytes!("../assets/wifi1.png")),
                up(include_bytes!("../assets/wifi2.png")),
                up(include_bytes!("../assets/wifi3.png")),
            ],
            wifi_off: up(include_bytes!("../assets/wifi_off.png")),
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
            fallback: HashSet::new(),
            missing: HashSet::new(),
            size: (0, 0),
            games: Vec::new(),
            recents: Vec::new(),
            rows: Vec::new(),
            focus: None,
            row_scroll: Vec::new(),
            row_target: Vec::new(),
            page_scroll: 0.0,
            page_target: 0.0,
            bg_key: None,
            bg_prev: None,
            bg_since: Instant::now(),
            boot_start: Instant::now(),
            time_override: None,
            sound_played: false,
            audio,
            playing: None,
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
            store_ch: std::sync::mpsc::channel(),
            wake: None,
            set_sec: 0,
            set_item: None,
            set_since: Instant::now(),
        }
    }

    /// Libera todas las texturas antes de que se destruya el renderer.
    pub fn shutdown(&mut self) {
        self.store_tex.clear();
        self.wall = None;
        self.arts.clear();
        self.texts.clear();
        self.shapes.clear();
        self.playing = None;
    }

    // ---------------------------------------------------------------- datos

    pub fn set_games(&mut self, games: Vec<Game>) {
        let keep = self.focused_game().map(|g| g.id.clone());
        let keep_store = match self.focus {
            Some(Focus::Store(i)) => Some(i),
            _ => None,
        };
        self.games = games;
        let mut rec: Vec<usize> = (0..self.games.len())
            .filter(|&i| self.games[i].last_played > 0)
            .collect();
        rec.sort_by_key(|&i| std::cmp::Reverse(self.games[i].last_played));
        rec.truncate(3);
        if rec.is_empty() && !self.games.is_empty() {
            rec.push(0); // sin historial: destacar el primero
        }
        self.recents = rec;

        let order = |p: &str| match p {
            "Steam" => 0,
            "Epic" => 1,
            _ => 2,
        };
        let mut rows: Vec<(String, Vec<usize>)> = Vec::new();
        for (i, g) in self.games.iter().enumerate() {
            match rows.iter_mut().find(|(p, _)| *p == g.platform) {
                Some((_, v)) => v.push(i),
                None => rows.push((g.platform.clone(), vec![i])),
            }
        }
        rows.sort_by(|a, b| order(&a.0).cmp(&order(&b.0)).then(a.0.cmp(&b.0)));
        self.rows = rows;
        self.row_scroll.resize(self.rows.len(), 0.0);
        self.row_target.resize(self.rows.len(), 0.0);

        // Conservar el juego enfocado si sigue existiendo.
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
    }

    // ---------------------------------------------------------------- fondo

    /// Carga el fondo elegido en Ajustes (o lo quita). Si el acento va sincronizado, lo toma
    /// del fondo.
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

    /// Cuándo toca el siguiente cuadro del fondo animado (para que el bucle despierte a tiempo).
    pub fn next_wake(&self) -> Option<Instant> {
        let w = self.wall.as_ref()?;
        w.frames.as_ref()?;
        self.focused.then_some(w.next)
    }

    /// Pasa al siguiente cuadro del fondo animado si ya toca.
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
                // Si el equipo se atrasó, no intentar recuperar los cuadros perdidos.
                w.next = (w.next + d).max(now);
                self.dirty = true;
            }
            // El hilo aún decodifica: reintentar enseguida.
            Err(std::sync::mpsc::TryRecvError::Empty) => w.next = now + Duration::from_millis(5),
            Err(_) => w.frames = None,
        }
    }

    // ---------------------------------------------------------------- tiendas

    /// Tiendas detectadas; `wake` despierta el bucle cuando llega su estado (abierta/cerrada).
    pub fn set_stores(&mut self, stores: Vec<Store>, wake: Option<Arc<dyn Fn() + Send + Sync>>) {
        self.store_tex = stores
            .iter()
            .map(|st| stores::icon(st).and_then(|img| upload(&self.tc, &img)))
            .collect();
        self.store_run = vec![false; stores.len()];
        self.stores = stores;
        self.wake = wake;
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

    /// Revisa en segundo plano qué tiendas están abiertas, tras cada espera (ms) indicada.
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

    /// Marca una tienda como abierta (para capturas de prueba).
    pub fn set_store_running(&mut self, i: usize, on: bool) {
        if let Some(r) = self.store_run.get_mut(i) {
            *r = on;
        }
        // Ignorar la revisión real de procesos que ya esté en camino.
        self.store_ch = std::sync::mpsc::channel();
    }

    fn open_store(&mut self, i: usize) {
        let Some(st) = self.stores.get(i) else { return };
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
        stores::close(st);
        self.set_status(i18n::fill(self.s.closing, name));
        self.refresh_stores(&[1500, 5000, 12000]);
    }

    /// Botón X (□ / Y en Nintendo), tecla X o clic derecho: cerrar la tienda enfocada.
    pub fn secondary(&mut self) {
        if self.reveal_focus() {
            return;
        }
        if let (Screen::Home, Some(Focus::Store(i))) = (self.screen, self.focus) {
            self.close_store(i);
        }
    }

    /// Clic derecho sobre un ícono de tienda: cerrarla.
    pub fn right_click(&mut self, wx: i32, wy: i32) {
        if let Some((Hit::Card(Focus::Store(i)), _)) = self.hit_at(wx, wy) {
            if self.screen == Screen::Home {
                self.focus = Some(Focus::Store(i));
                self.close_store(i);
            }
        }
    }

    pub fn rescan(&mut self) {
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

    // ---------------------------------------------------------------- navegación

    fn lay(&self) -> Lay {
        Lay::new(
            self.size.0.max(1) as f32,
            self.size.1.max(1) as f32,
            self.sides() > 0,
        )
    }

    /// Columna de la fila `r` más cercana a la posición horizontal `x` en pantalla.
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

    fn home_step(&mut self, d: Dir) {
        let ns = self.visible_stores();
        let Some(f) = self.focus else {
            // Biblioteca vacía: solo quedan las tiendas.
            if ns > 0 {
                self.focus = Some(Focus::Store(0));
                self.dirty = true;
            }
            return;
        };
        let l = self.lay();
        let sides = self.sides();
        let nrows = self.rows.len();
        let has_games = !self.games.is_empty();
        let feat_cx = l.feat.0 + l.feat.2 / 2.0;
        let side_cx = l.side.0 + l.side.1 / 2.0;
        let next = match (f, d) {
            (Focus::Store(i), Dir::Left) if i > 0 => Some(Focus::Store(i - 1)),
            (Focus::Store(i), Dir::Right) if i + 1 < ns => Some(Focus::Store(i + 1)),
            (Focus::Store(_), Dir::Down) if has_games => Some(Focus::Feature),
            (Focus::Feature, Dir::Up) if ns > 0 => Some(Focus::Store(0)),
            (Focus::Side(0), Dir::Up) if ns > 0 => Some(Focus::Store(ns - 1)),
            (Focus::Feature, Dir::Right) if sides > 0 => Some(Focus::Side(0)),
            (Focus::Feature, Dir::Down) if nrows > 0 => {
                Some(Focus::Row(0, self.nearest(&l, 0, feat_cx)))
            }
            (Focus::Side(k), Dir::Down) if k + 1 < sides => Some(Focus::Side(k + 1)),
            (Focus::Side(_), Dir::Down) if nrows > 0 => {
                Some(Focus::Row(0, self.nearest(&l, 0, side_cx)))
            }
            (Focus::Side(k), Dir::Up) if k > 0 => Some(Focus::Side(k - 1)),
            (Focus::Side(_), Dir::Left) => Some(Focus::Feature),
            (Focus::Row(r, c), Dir::Left) if c > 0 => Some(Focus::Row(r, c - 1)),
            (Focus::Row(r, c), Dir::Right) if c + 1 < self.rows[r].1.len() => {
                Some(Focus::Row(r, c + 1))
            }
            (Focus::Row(r, c), Dir::Up) | (Focus::Row(r, c), Dir::Down) => {
                let x = l.cover_x(c, self.row_target[r]) + l.cw / 2.0;
                if d == Dir::Down && r + 1 < nrows {
                    Some(Focus::Row(r + 1, self.nearest(&l, r + 1, x)))
                } else if d == Dir::Up && r > 0 {
                    Some(Focus::Row(r - 1, self.nearest(&l, r - 1, x)))
                } else if d == Dir::Up && sides > 0 && x > l.side.0 {
                    Some(Focus::Side(sides - 1))
                } else if d == Dir::Up {
                    Some(Focus::Feature)
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(n) = next {
            self.focus = Some(n);
            self.follow_focus(&l);
            self.dirty = true;
        }
    }

    /// Ajusta los objetivos de desplazamiento para que lo enfocado quede visible.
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

    /// Puntero encima: ilumina lo que hay debajo como si se hubiera elegido con las flechas
    /// (sin desplazar la pantalla, para que nada "salte" bajo el ratón).
    pub fn hover(&mut self, wx: i32, wy: i32) {
        let hit = self.hit_at(wx, wy).map(|(h, _)| h);
        if hit != self.hover {
            self.hover = hit;
            self.dirty = true;
        }
        // Al apartar el ratón se apaga el resaltado (con flechas o control sigue visible).
        if hit.is_none() != self.mouse_away {
            self.mouse_away = hit.is_none();
            self.dirty = true;
        }
        match hit {
            Some(Hit::Card(f)) if self.screen == Screen::Home && self.focus != Some(f) => {
                self.focus = Some(f);
                self.dirty = true;
            }
            Some(h) if self.screen == Screen::Settings => self.settings_hover(h),
            _ => {}
        }
    }

    /// Clic: enfoca; si ya estaba enfocado, lo activa (abre el juego, cambia la opción…).
    pub fn click(&mut self, wx: i32, wy: i32) {
        let Some((hit, r)) = self.hit_at(wx, wy) else {
            return;
        };
        match (self.screen, hit) {
            (_, Hit::Gear) => self.toggle_settings(),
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
            _ => {}
        }
    }

    pub fn toggle_settings(&mut self) {
        self.screen = match self.screen {
            Screen::Home => {
                self.set_item = None;
                Screen::Settings
            }
            Screen::Settings => Screen::Home,
        };
        if self.screen == Screen::Settings {
            self.walls = wallpaper::list();
        }
        self.mouse_away = false;
        self.set_since = Instant::now();
        self.dirty = true;
    }

    /// Vuelve a mostrar el foco oculto por el ratón. Devuelve true si estaba oculto: esa
    /// pulsación solo lo muestra (para no lanzar algo que no se veía seleccionado).
    fn reveal_focus(&mut self) -> bool {
        if self.mouse_away {
            self.mouse_away = false;
            self.dirty = true;
            return true;
        }
        false
    }

    /// Foco tal como se dibuja (ninguno si el ratón se apartó).
    fn shown_focus(&self) -> Option<Focus> {
        if self.mouse_away {
            None
        } else {
            self.focus
        }
    }

    /// Acción de un botón de la barra inferior pulsado con el ratón o el dedo.
    fn press(&mut self, b: Btn) {
        self.mouse_away = false;
        match b {
            Btn::Confirm => self.confirm(),
            Btn::Refresh => self.rescan(),
            Btn::Back => self.back(false),
            Btn::Menu => self.toggle_settings(),
            Btn::Close => self.secondary(),
        }
        self.dirty = true;
    }

    /// Botón A / Enter.
    pub fn confirm(&mut self) {
        if self.reveal_focus() {
            return;
        }
        match self.screen {
            Screen::Home => self.launch_focused(),
            Screen::Settings => self.settings_confirm(),
        }
    }

    /// Botón B / Esc: retrocede; en Inicio, Esc abre Ajustes.
    pub fn back(&mut self, from_keyboard: bool) {
        match self.screen {
            Screen::Settings => self.settings_back(),
            Screen::Home if from_keyboard => self.toggle_settings(),
            Screen::Home => {}
        }
    }

    pub fn step(&mut self, d: Dir) {
        if self.reveal_focus() {
            return;
        }
        match self.screen {
            Screen::Home => self.home_step(d),
            Screen::Settings => self.settings_step(d),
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
        let tpl = if library::launch(&g) {
            self.s.launching
        } else {
            self.s.failed
        };
        self.set_status(i18n::fill(tpl, &g.name));
    }

    // ---------------------------------------------------------------- recursos

    /// Recoge lo que terminaron de cargar los hilos y el estado de red.
    pub fn poll_background(&mut self) {
        self.advance_wallpaper();
        while let Ok(run) = self.store_ch.1.try_recv() {
            if run.len() == self.store_run.len() && run != self.store_run {
                self.store_run = run;
                self.dirty = true;
            }
        }
        while let Ok(Loaded { key, img, fallback }) = self.loader.rx.try_recv() {
            self.pending.remove(&key);
            match img.and_then(|i| upload(&self.tc, &i)) {
                Some(t) => {
                    self.arts.insert(key.clone(), t);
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
        while let Ok(n) = self.net_rx.try_recv() {
            self.net = n;
            self.dirty = true;
        }
    }

    pub fn pending_loads(&self) -> usize {
        self.pending.len()
    }

    pub fn wait_one_load(&mut self, timeout: std::time::Duration) {
        if let Ok(l) = self.loader.rx.recv_timeout(timeout) {
            // Reinyectar en el flujo normal.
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

    pub fn tick_clock(&mut self) {
        self.clock = status::clock(self.settings.clock_24h);
        self.battery = status::battery();
        self.dirty = true;
    }

    /// Pide un arte (si no está listo devuelve la clave igualmente para dibujar un marcador).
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

    /// Dibuja un texto ya cacheado; devuelve (ancho, alto).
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
            (InputKind::Keyboard, Btn::Close) => "X",
            (InputKind::Nintendo, Btn::Close) => "Y",
            (_, Btn::Close) => "X",
        }
    }

    /// Ancho que ocupará el glifo de un botón con diámetro `d`.
    fn glyph_width(&mut self, b: Btn, d: f32) -> f32 {
        if self.input == InputKind::Keyboard {
            let (tw, _) = self.text_size(self.glyph_label(b), d * 0.5, true);
            tw + d * 0.6
        } else {
            d
        }
    }

    /// Dibuja el glifo del botón como en el control que se está usando.
    /// `light`: sobre el botón de acento (fondo blanco en vez de gris).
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
        // Botón de menú (≡) en Xbox, PlayStation y otros: tres líneas.
        if b == Btn::Menu && self.input != InputKind::Nintendo {
            let (lw, lh) = (d * 0.44, (d * 0.07).max(1.5));
            for k in 0..3 {
                let ly = y + d * 0.32 + k as f32 * d * 0.16;
                fill(&mut self.canvas, x + (d - lw) / 2.0, ly, lw, lh, neutral, a);
            }
            return w;
        }
        if self.input == InputKind::PlayStation {
            let (icon, col) = match b {
                Btn::Confirm => (&mut self.icons.ps_cross, (110, 160, 235)),
                Btn::Refresh => (&mut self.icons.ps_triangle, (60, 200, 160)),
                Btn::Back | Btn::Menu => (&mut self.icons.ps_circle, (235, 100, 100)),
                Btn::Close => (&mut self.icons.ps_square, (215, 130, 200)),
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

    /// Sombra + (arte o marcador) + borde de selección. Devuelve si el arte es de respaldo.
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
                self.anim_reason = "fundido arte";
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

    // ---------------------------------------------------------------- dibujo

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

        let l = self.lay();
        let sc = l.sc;
        let t = self
            .time_override
            .unwrap_or_else(|| self.boot_start.elapsed().as_secs_f32());
        let t = if self.settings.boot_animation {
            boot_clock(t)
        } else {
            t
        };
        // Sin animación de arranque, la interfaz entra de inmediato (con su entrada escalonada).
        let ui_t = if self.settings.boot_animation {
            t
        } else {
            t + T_UI - 0.05
        };
        if ui_t < T_DONE {
            self.animating = true;
            self.anim_reason = "arranque";
        }
        if self.settings.boot_animation
            && self.settings.boot_sound
            && !self.sound_played
            && t >= T_LAND
        {
            self.sound_played = true;
            if let (Some(audio), Some(wav)) = (&self.audio, sound::parse_wav(sound::LATIDO)) {
                self.playing = sound::play(audio, &wav);
            }
        }

        // Desplazamientos suaves.
        for r in 0..self.rows.len() {
            if approach(&mut self.row_scroll[r], self.row_target[r], dt) {
                self.animating = true;
                self.anim_reason = "scroll fila";
            }
        }
        if approach(&mut self.page_scroll, self.page_target, dt) {
            self.animating = true;
            self.anim_reason = "scroll página";
        }

        self.canvas.set_blend_mode(BlendMode::Blend);
        self.canvas
            .set_draw_color(sdl2::pixels::Color::RGB(BG.0, BG.1, BG.2));
        self.canvas.clear();

        // 1) Fondo difuminado del juego enfocado, con fundido al cambiar.
        let bg_a = intro(ui_t, T_LOGO_OUT, 0.8);
        if let Some(w) = self.wall.as_mut() {
            // Fondo propio: cubre la pantalla recortando lo que sobre, sin deformar.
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
            self.anim_reason = "fondo";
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
        // Velo para que el texto se lea; más ligero sobre un fondo propio para que se vea.
        let veil = if self.wall.is_some() { 0.5 } else { 0.78 };
        fill(&mut self.canvas, 0.0, 0.0, l.w, l.h, tint, veil * bg_a);

        // 2) Contenido (desplazado verticalmente).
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

        // 3) Degradado inferior para que se lean los botones.
        let fh = 150.0 * sc;
        let gk = self.shape("fade".into(), || {
            RgbaImage::from_fn(1, 128, |_, y| {
                image::Rgba([255, 255, 255, ((y as f32 / 127.0).powf(1.6) * 235.0) as u8])
            })
        });
        let fade_a = intro(ui_t, T_UI, 0.5);
        self.draw_shape(&gk, 0.0, l.h - fh, l.w, fh, fade_a, BG);

        // Degradado superior: al desplazar la página, el contenido pasa por debajo de la barra.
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

        // 4) Barra superior, botones y aviso (o la pantalla de Ajustes encima).
        if self.screen == Screen::Settings {
            self.draw_settings(&l);
        } else {
            self.draw_topbar(&l, ui_t);
        }
        self.draw_footer(&l, ui_t);

        // 5) Pluma de arranque encima de todo.
        if self.settings.boot_animation && t < T_UI + 0.2 {
            self.draw_boot(&l, t);
        }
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

        // Tarjeta destacada.
        if let Some(&gi) = self.recents.first() {
            let p = intro(ui_t, 2.2, 0.6);
            let (x, y, w, h) = l.feat;
            let y = y - ps + 50.0 * sc * (1.0 - p);
            let sel = self.shown_focus() == Some(Focus::Feature);
            self.card(Kind::Feature, gi, x, y, w, h, 22.0 * sc, sel, p);
            let g = self.games[gi].clone();
            let tag = if g.last_played > 0 {
                s.continue_playing
            } else {
                s.featured
            };
            self.draw_text(
                tag,
                24.0 * sc,
                true,
                None,
                x + 44.0 * sc,
                y + 40.0 * sc,
                SOFT,
                p,
            );
            // Logo si existe; si no, el nombre.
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
                let (_, th) = self.draw_text(
                    &g.name,
                    76.0 * sc,
                    true,
                    Some(w * 0.55),
                    x + 44.0 * sc,
                    ty,
                    WHITE,
                    p,
                );
                ty += th + 10.0 * sc;
            }
            let meta = if g.last_played > 0 {
                format!(
                    "{}  ·  {}",
                    platform_label(&g.platform),
                    i18n::ago(lang, now_s - g.last_played)
                )
            } else {
                platform_label(&g.platform).to_string()
            };
            self.draw_text(&meta, 28.0 * sc, false, None, x + 44.0 * sc, ty, SOFT, p);
            // Botón Jugar (con el glifo del control en uso).
            let bh = 72.0 * sc;
            let d = 40.0 * sc;
            let gw = self.glyph_width(Btn::Confirm, d);
            let (jw, jh) = self.text_size(s.play, 36.0 * sc, true);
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
                s.play,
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

        // Recientes a la derecha.
        for k in 0..self.sides() {
            let gi = self.recents[k + 1];
            let p = intro(ui_t, 2.35 + 0.09 * k as f32, 0.55);
            let (x, w, h) = l.side;
            let x = x + 80.0 * sc * (1.0 - p);
            let y = l.side_y(k) - ps;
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
            let (_, nh) = self.text_size(&g.name, 36.0 * sc, true);
            self.draw_text(
                &g.name,
                36.0 * sc,
                true,
                Some(w - 56.0 * sc),
                x + 28.0 * sc,
                y + h - nh - 26.0 * sc,
                WHITE,
                p,
            );
        }

        // Filas por plataforma.
        let rows = self.rows.clone();
        for (r, (label, items)) in rows.iter().enumerate() {
            let ly = l.row_label_y(r) - ps;
            if ly > l.h || ly + l.row_h < 0.0 {
                continue;
            }
            let pl = intro(ui_t, 2.55 + 0.1 * r as f32, 0.4);
            self.draw_text(
                platform_label(label),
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
                    continue; // se dibuja al final, encima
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
                    self.cover_title(gi, x, y, w, h, p, sc); // el nombre ya va dentro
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

    /// Nombre sobre una portada generada (cuando no hay arte).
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
        let s = self.s;
        self.draw_text(s.home, 40.0 * sc, true, None, l.m, 40.0 * sc + dy, WHITE, p);
        let (title_w, _) = self.text_size(s.home, 40.0 * sc, true);
        self.draw_stores(l.m + title_w + 44.0 * sc, 64.0 * sc + dy, sc, p);

        // De derecha a izquierda: % batería, batería, Wi-Fi, Bluetooth, hora.
        let mut x = l.w - l.m;
        let cy = 64.0 * sc + dy; // línea central
        if let Some(b) = self.battery {
            let pct = format!("{}%", b.percent);
            let (tw, th) = self.text_size(&pct, 28.0 * sc, false);
            x -= tw;
            self.draw_text(&pct, 28.0 * sc, false, None, x, cy - th / 2.0, WHITE, p);
            let (bw, bh) = (52.0 * sc, 26.0 * sc);
            x -= bw + 14.0 * sc;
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
        }
        let ic = 34.0 * sc;
        if let Some(bars) = self.net.wifi {
            x -= ic + 18.0 * sc;
            let t = &mut self.icons.wifi[bars.min(3) as usize];
            blit(&mut self.canvas, t, x, cy - ic / 2.0, ic, ic, p, WHITE);
        } else if self.net.bt.is_some() {
            // nada: sin adaptador inalámbrico no se muestra el ícono
        }
        let _ = &self.icons.wifi_off; // reservado para "Wi-Fi apagado" cuando se pueda distinguir
        if let Some(on) = self.net.bt {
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
        // Engrane de Ajustes (clic con el ratón; con control: botón Menú).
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

    /// Íconos pequeños de las tiendas junto al título; un punto debajo si está abierta.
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
                // Sin ícono instalado: cuadro con la inicial.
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
            // Nombre de la tienda enfocada, a la derecha de los íconos.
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
        let items: Vec<(Btn, &str)> = match self.screen {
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
                    (Btn::Confirm, s.play),
                    (Btn::Refresh, s.refresh),
                    (Btn::Menu, s.settings),
                ],
            },
            Screen::Settings => vec![(Btn::Confirm, s.change), (Btn::Back, s.back)],
        };
        // Con teclado/ratón o pantalla táctil, cada acción es un botón que se puede pulsar.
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
        // Caída meciéndose.
        let pf = clamp01(t / 1.15);
        let fall = ease_out(pf);
        let sway = (1.0 - pf).powf(1.3);
        let dx = 80.0 * sc * (2.0 * PI * 1.1 * pf).sin() * sway;
        let rot = 18.0 * (2.0 * PI * 1.1 * pf).cos() * sway;
        let fy = cy - 300.0 * sc * (1.0 - fall) - 40.0 * sc * out;
        let a = clamp01(pf * 3.0) * (1.0 - out);
        let size = 240.0 * sc;
        // Brillo y onda al posarse (el "latido").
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
            &mut self.icons.feather,
            cx + dx,
            fy,
            size,
            size,
            rot,
            a,
            acc,
        );
        // Nombre.
        let pw = ease_out((t - 1.05) / 0.45);
        let name = "LiteLauncher";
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

/// Nombre a mostrar de la plataforma en los títulos de fila.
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
    fn disposicion_cabe_en_pantallas_comunes() {
        for (w, h) in [
            (1920.0, 1080.0),
            (1920.0, 1200.0),
            (1280.0, 800.0),
            (2560.0, 1440.0),
        ] {
            let l = Lay::new(w, h, true);
            let right = l.side.0 + l.side.1;
            assert!(right <= w - l.m + 1.0, "{w}x{h}: se sale ({right})");
            assert!(l.feat.2 > l.side.1);
            assert!(l.cover_y(0) + l.ch < h, "{w}x{h}: la primera fila no cabe");
        }
    }

    #[test]
    fn acercamiento_converge() {
        let mut v = 0.0;
        let mut frames = 0;
        while approach(&mut v, 100.0, 1.0 / 60.0) {
            frames += 1;
            assert!(frames < 120);
        }
        assert_eq!(v, 100.0);
    }
}

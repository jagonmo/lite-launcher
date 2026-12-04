//! LiteLauncher: interfaz mínima a pantalla completa para lanzar juegos con control.
//! Solo redibuja cuando algo cambia y no hace nada mientras un juego tiene el foco.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod i18n;
mod library;
mod platform;
mod text;

use library::{Game, Launch};
use sdl2::controller::{Axis, Button, GameController};
use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::Keycode;
use sdl2::pixels::{Color, PixelFormatEnum};
use sdl2::rect::Rect;
use sdl2::render::{BlendMode, Canvas, Texture, TextureCreator};
use sdl2::video::{Window, WindowContext};
use sdl2::{EventPump, GameControllerSubsystem};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const REPEAT_DELAY: Duration = Duration::from_millis(350);
const REPEAT_RATE: Duration = Duration::from_millis(110);
const STATUS_TIME: Duration = Duration::from_secs(4);
const STICK_ON: i32 = 16000;

const BG: Color = Color::RGB(14, 16, 22);
const TILE: Color = Color::RGB(32, 36, 46);
const TILE_SEL: Color = Color::RGB(52, 60, 78);
const ACCENT: Color = Color::RGB(90, 170, 255);
const TEXT: (u8, u8, u8) = (235, 238, 245);
const DIM: (u8, u8, u8) = (140, 148, 165);

fn platform_color(p: &str) -> (u8, u8, u8) {
    match p {
        "Steam" => (102, 192, 244),
        "Epic" => (200, 200, 200),
        _ => (186, 160, 255), // agregados a mano ("PC" u otra etiqueta)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Dir {
    Up,
    Down,
    Left,
    Right,
}

// ------------------------------------------------------------------ texturas de texto

/// Textura de texto. Se destruye explícitamente (feature `unsafe_textures`).
struct Tex {
    t: Option<Texture>,
    w: u32,
    h: u32,
}

impl Drop for Tex {
    fn drop(&mut self) {
        if let Some(t) = self.t.take() {
            // SAFETY: App suelta todos los Tex antes de destruir el renderer (orden de campos + shutdown()).
            unsafe { t.destroy() };
        }
    }
}

fn make_text(
    tc: &TextureCreator<WindowContext>,
    font: &fontdue::Font,
    s: &str,
    px: f32,
    color: (u8, u8, u8),
    wrap: Option<f32>,
) -> Option<Tex> {
    let r = text::render(font, s, px, color, wrap)?;
    // ABGR8888 en little-endian = bytes R,G,B,A en memoria.
    let mut t = tc
        .create_texture_static(PixelFormatEnum::ABGR8888, r.w, r.h)
        .ok()?;
    t.update(None, &r.rgba, (r.w * 4) as usize).ok()?;
    t.set_blend_mode(BlendMode::Blend);
    Some(Tex {
        t: Some(t),
        w: r.w,
        h: r.h,
    })
}

/// Dibuja recortando a `max_h` (para que los nombres largos no se salgan del tile).
fn draw(canvas: &mut Canvas<Window>, t: &Tex, x: i32, y: i32, max_h: Option<u32>) {
    if let Some(tex) = &t.t {
        let h = max_h.map_or(t.h, |m| m.min(t.h));
        let _ = canvas.copy(tex, Rect::new(0, 0, t.w, h), Rect::new(x, y, t.w, h));
    }
}

// ------------------------------------------------------------------ app

struct App {
    // Orden de campos = orden de destrucción: primero las texturas, al final el canvas.
    names: Vec<Option<Tex>>,
    small: HashMap<String, Tex>,
    tc: TextureCreator<WindowContext>,
    canvas: Canvas<Window>,

    fonts: text::Fonts,
    s: &'static i18n::Strings,
    games: Vec<Game>,

    layout_h: u32,
    cache_tile_w: i32,
    sel: usize,
    scroll_row: usize,
    cols: usize,
    dirty: bool,
    focused: bool,
    running: bool,

    held: Option<Dir>,
    stick: Option<Dir>,
    next_repeat: Instant,
    left: (i32, i32),

    status: String,
    status_until: Option<Instant>,
}

impl App {
    fn clear_caches(&mut self) {
        self.names.clear();
        self.names.resize_with(self.games.len(), || None);
        self.small.clear();
    }

    fn rescan(&mut self) {
        let keep = self.games.get(self.sel).map(|g| g.launch.clone());
        self.games = library::scan_all();
        self.names.clear();
        self.names.resize_with(self.games.len(), || None);
        self.sel = keep
            .and_then(|k| self.games.iter().position(|g| g.launch == k))
            .unwrap_or(0);
        self.dirty = true;
    }

    fn add_custom(&mut self, path: &str) {
        match library::custom::add(&platform::config_file(), path, None) {
            Ok(name) => {
                self.rescan();
                let is_it =
                    |g: &Game| matches!(&g.launch, Launch::Exec { program, .. } if program == path);
                if let Some(i) = self.games.iter().position(is_it) {
                    self.sel = i;
                }
                self.set_status(i18n::fill(self.s.added, &name));
            }
            Err(e) => self.set_status(format!("{} ({e})", i18n::fill(self.s.add_failed, path))),
        }
    }

    fn set_status(&mut self, msg: String) {
        self.status = msg;
        self.status_until = Some(Instant::now() + STATUS_TIME);
        self.dirty = true;
    }

    fn launch(&mut self) {
        let Some(g) = self.games.get(self.sel).cloned() else {
            return;
        };
        let tpl = if library::launch(&g) {
            self.s.launching
        } else {
            self.s.failed
        };
        self.set_status(i18n::fill(tpl, &g.name));
    }

    // ---- navegación

    fn step(&mut self, d: Dir) {
        let n = self.games.len();
        if n == 0 {
            return;
        }
        let (c, mut s) = (self.cols.max(1), self.sel);
        match d {
            Dir::Left if s % c > 0 => s -= 1,
            Dir::Right if s % c < c - 1 && s + 1 < n => s += 1,
            Dir::Up if s >= c => s -= c,
            Dir::Down if s + c < n => s += c,
            Dir::Down if s / c < (n - 1) / c => s = n - 1, // última fila incompleta
            _ => {}
        }
        if s != self.sel {
            self.sel = s;
            self.dirty = true;
        }
    }

    fn press(&mut self, d: Dir) {
        self.step(d);
        self.held = Some(d);
        self.next_repeat = Instant::now() + REPEAT_DELAY;
    }

    fn release(&mut self, d: Option<Dir>) {
        if d.is_some() && self.held == d {
            self.held = None;
        }
    }

    fn update_stick(&mut self) {
        let (x, y) = self.left;
        let d = if y.abs() >= x.abs() {
            if y <= -STICK_ON {
                Some(Dir::Up)
            } else if y >= STICK_ON {
                Some(Dir::Down)
            } else {
                None
            }
        } else if x <= -STICK_ON {
            Some(Dir::Left)
        } else if x >= STICK_ON {
            Some(Dir::Right)
        } else {
            None
        };
        if d == self.stick {
            return;
        }
        let old = self.stick;
        self.release(old);
        self.stick = d;
        if let Some(d) = d {
            self.press(d);
        }
    }

    // ---- dibujo

    fn ensure_small(&mut self, s: &str, color: (u8, u8, u8), px: f32) -> String {
        let key = format!("{s}#{color:?}");
        if !self.small.contains_key(&key) {
            if let Some(t) = make_text(&self.tc, &self.fonts.regular, s, px, color, None) {
                self.small.insert(key.clone(), t);
            }
        }
        key
    }

    fn render(&mut self) {
        let (w, h) = self.canvas.output_size().unwrap_or((1280, 720));
        if h != self.layout_h {
            self.layout_h = h;
            self.clear_caches();
        }
        let sc = h as f32 / 1080.0;
        let (w, h) = (w as i32, h as i32);
        let px = |v: f32| (v * sc) as i32;
        let (margin, pad, border) = (px(24.0), px(18.0), px(4.0).max(2));
        let (header, footer) = (px(120.0), px(72.0));
        self.cols = ((w - margin) / px(440.0).max(1)).max(1) as usize;
        let cols = self.cols as i32;
        let tile_w = (w - margin * (cols + 1)) / cols;
        let tile_h = (tile_w as f32 * 0.42) as i32;
        let vis_rows = ((h - header - footer + margin) / (tile_h + margin)).max(1) as usize;

        if tile_w != self.cache_tile_w {
            self.names.iter_mut().for_each(|t| *t = None);
            self.cache_tile_w = tile_w;
        }

        let n = self.games.len();
        if n > 0 {
            self.sel = self.sel.min(n - 1);
            let row = self.sel / self.cols;
            if row < self.scroll_row {
                self.scroll_row = row;
            }
            if row >= self.scroll_row + vis_rows {
                self.scroll_row = row + 1 - vis_rows;
            }
        }

        let (f_title, f_tile, f_small) = (46.0 * sc, 30.0 * sc, 22.0 * sc);
        self.canvas.set_draw_color(BG);
        self.canvas.clear();

        // Encabezado
        let title = make_text(
            &self.tc,
            &self.fonts.bold,
            self.s.title,
            f_title,
            TEXT,
            None,
        );
        let tw = title.as_ref().map_or(0, |t| t.w as i32);
        let th = title.as_ref().map_or(0, |t| t.h as i32);
        if let Some(t) = &title {
            draw(&mut self.canvas, t, margin, (header - th) / 2, None);
        }
        let count = format!(
            "{n} {}",
            if n == 1 {
                self.s.game_one
            } else {
                self.s.game_many
            }
        );
        let key = self.ensure_small(&count, DIM, f_small);
        if let Some(t) = self.small.get(&key) {
            draw(
                &mut self.canvas,
                t,
                margin * 2 + tw,
                (header - th) / 2 + (th - t.h as i32) / 2 + th / 8,
                None,
            );
        }
        drop(title);

        // Tiles
        let first = self.scroll_row * self.cols;
        let last = n.min((self.scroll_row + vis_rows) * self.cols);
        for i in first..last {
            let (c, r) = (
                (i % self.cols) as i32,
                (i / self.cols - self.scroll_row) as i32,
            );
            let rc = Rect::new(
                margin + c * (tile_w + margin),
                header + r * (tile_h + margin),
                tile_w as u32,
                tile_h as u32,
            );
            if i == self.sel {
                self.canvas.set_draw_color(ACCENT);
                let _ = self.canvas.fill_rect(Rect::new(
                    rc.x() - border,
                    rc.y() - border,
                    rc.width() + 2 * border as u32,
                    rc.height() + 2 * border as u32,
                ));
                self.canvas.set_draw_color(TILE_SEL);
            } else {
                self.canvas.set_draw_color(TILE);
            }
            let _ = self.canvas.fill_rect(rc);

            let plat = self.games[i].platform.clone();
            let key = self.ensure_small(&plat, platform_color(&plat), f_small);
            let plat_h = self.small.get(&key).map_or(0, |t| t.h as i32);
            if let Some(t) = self.small.get(&key) {
                draw(&mut self.canvas, t, rc.x() + pad, rc.y() + pad, None);
            }
            if self.names[i].is_none() {
                self.names[i] = make_text(
                    &self.tc,
                    &self.fonts.regular,
                    &self.games[i].name,
                    f_tile,
                    TEXT,
                    Some((tile_w - 2 * pad) as f32),
                );
            }
            let ny = rc.y() + pad + plat_h + pad / 2;
            let max_h = (rc.y() + rc.height() as i32 - pad - ny).max(0) as u32;
            if let Some(t) = &self.names[i] {
                draw(&mut self.canvas, t, rc.x() + pad, ny, Some(max_h));
            }
        }

        if n == 0 {
            if let Some(t) = make_text(
                &self.tc,
                &self.fonts.regular,
                self.s.empty,
                f_tile,
                DIM,
                None,
            ) {
                draw(
                    &mut self.canvas,
                    &t,
                    (w - t.w as i32) / 2,
                    (h - t.h as i32) / 2,
                    None,
                );
            }
        }

        // Pie: estado a la izquierda (no tapa los tiles), botones a la derecha
        let hint = format!("A  {}      Y  {}", self.s.play, self.s.refresh);
        let key = self.ensure_small(&hint, DIM, f_small);
        if let Some(t) = self.small.get(&key) {
            draw(
                &mut self.canvas,
                t,
                w - margin - t.w as i32,
                h - footer + (footer - t.h as i32) / 2,
                None,
            );
        }
        if !self.status.is_empty() {
            if let Some(t) = make_text(
                &self.tc,
                &self.fonts.bold,
                &self.status,
                f_small * 1.1,
                TEXT,
                None,
            ) {
                draw(
                    &mut self.canvas,
                    &t,
                    margin,
                    h - footer + (footer - t.h as i32) / 2,
                    None,
                );
            }
        }

        self.canvas.present();
    }

    // ---- eventos

    fn handle(&mut self, e: Event, gcs: &GameControllerSubsystem, pads: &mut Vec<GameController>) {
        match e {
            Event::Quit { .. } => self.running = false,
            Event::Window { win_event, .. } => match win_event {
                WindowEvent::FocusGained => {
                    // Volvimos de un juego (o arrancamos): refrescar por si se instaló algo.
                    self.focused = true;
                    self.rescan();
                }
                WindowEvent::FocusLost => {
                    self.focused = false;
                    self.held = None;
                    self.stick = None;
                }
                _ => self.dirty = true,
            },
            Event::ControllerDeviceAdded { which, .. } => {
                if let Ok(c) = gcs.open(which) {
                    pads.push(c);
                }
            }
            Event::ControllerDeviceRemoved { which, .. } => {
                pads.retain(|c| c.instance_id() != which)
            }
            // Arrastrar un .exe / acceso directo a la ventana lo agrega a games.json.
            Event::DropFile { filename, .. } => self.add_custom(&filename),
            _ if !self.focused => {}
            Event::ControllerButtonDown { button, .. } => match button {
                Button::DPadUp => self.press(Dir::Up),
                Button::DPadDown => self.press(Dir::Down),
                Button::DPadLeft => self.press(Dir::Left),
                Button::DPadRight => self.press(Dir::Right),
                Button::A => self.launch(),
                Button::Y => self.rescan(),
                _ => {}
            },
            Event::ControllerButtonUp { button, .. } => self.release(match button {
                Button::DPadUp => Some(Dir::Up),
                Button::DPadDown => Some(Dir::Down),
                Button::DPadLeft => Some(Dir::Left),
                Button::DPadRight => Some(Dir::Right),
                _ => None,
            }),
            Event::ControllerAxisMotion { axis, value, .. } => {
                match axis {
                    Axis::LeftX => self.left.0 = value as i32,
                    Axis::LeftY => self.left.1 = value as i32,
                    _ => return,
                }
                self.update_stick();
            }
            Event::KeyDown {
                keycode: Some(k),
                repeat: false,
                ..
            } => {
                if let Some(d) = key_dir(k) {
                    self.press(d)
                } else if k == Keycode::Return {
                    self.launch()
                } else if k == Keycode::F5 {
                    self.rescan()
                } else if k == Keycode::Escape {
                    self.running = false // útil al desarrollar
                }
            }
            Event::KeyUp {
                keycode: Some(k), ..
            } => self.release(key_dir(k)),
            _ => {}
        }
    }

    fn run(&mut self, pump: &mut EventPump, gcs: &GameControllerSubsystem) {
        let mut pads: Vec<GameController> = Vec::new();
        for i in 0..gcs.num_joysticks().unwrap_or(0) {
            if gcs.is_game_controller(i) {
                if let Ok(c) = gcs.open(i) {
                    pads.push(c);
                }
            }
        }

        while self.running {
            if self.dirty && self.focused {
                self.render();
                self.dirty = false;
            }

            // Bloquea hasta el siguiente evento: 0 % de CPU en reposo.
            let now = Instant::now();
            let mut timeout: Option<Duration> = None;
            if self.held.is_some() {
                timeout = Some(self.next_repeat.saturating_duration_since(now));
            }
            if let Some(until) = self.status_until {
                let t = until.saturating_duration_since(now);
                timeout = Some(timeout.map_or(t, |x| x.min(t)));
            }
            let first = match timeout {
                None => Some(pump.wait_event()),
                Some(t) => pump.wait_event_timeout(t.as_millis().max(1) as u32),
            };
            if let Some(e) = first {
                self.handle(e, gcs, &mut pads);
                let rest: Vec<Event> = pump.poll_iter().collect();
                for e in rest {
                    self.handle(e, gcs, &mut pads);
                }
            }

            let now = Instant::now();
            if let Some(d) = self.held {
                if now >= self.next_repeat {
                    self.step(d);
                    self.next_repeat = now + REPEAT_RATE;
                }
            }
            if self.status_until.is_some_and(|u| now >= u) {
                self.status.clear();
                self.status_until = None;
                self.dirty = true;
            }
        }
    }

    /// Libera las texturas antes de que se destruya el renderer.
    fn shutdown(&mut self) {
        self.names.clear();
        self.small.clear();
    }
}

fn key_dir(k: Keycode) -> Option<Dir> {
    if k == Keycode::Up {
        Some(Dir::Up)
    } else if k == Keycode::Down {
        Some(Dir::Down)
    } else if k == Keycode::Left {
        Some(Dir::Left)
    } else if k == Keycode::Right {
        Some(Dir::Right)
    } else {
        None
    }
}

fn demo_games() -> Vec<Game> {
    [
        ("Alan Wake 2", "Epic"),
        ("Baldur's Gate 3", "Steam"),
        ("Celeste", "Steam"),
        ("Death Stranding Director's Cut", "Epic"),
        ("Hades", "Steam"),
        ("Hollow Knight", "Steam"),
        ("Portal 2", "Steam"),
        ("Rocket League", "Epic"),
        ("Stardew Valley", "Steam"),
        ("The Witcher 3: Wild Hunt – Complete Edition", "Steam"),
    ]
    .into_iter()
    .map(|(n, p)| Game {
        name: n.into(),
        platform: p.into(),
        launch: Launch::Uri(String::new()),
    })
    .collect()
}

/// Mensaje para las opciones de línea de comandos: consola y, en Windows, también ventana
/// (el .exe de release no tiene consola).
fn notify(msg: &str) {
    println!("{msg}");
    if cfg!(all(windows, not(debug_assertions))) {
        let _ = sdl2::messagebox::show_simple_message_box(
            sdl2::messagebox::MessageBoxFlag::INFORMATION,
            "LiteLauncher",
            msg,
            None,
        );
    }
}

fn fail(msg: &str) -> ! {
    let _ = sdl2::messagebox::show_simple_message_box(
        sdl2::messagebox::MessageBoxFlag::ERROR,
        "LiteLauncher",
        msg,
        None,
    );
    eprintln!("LiteLauncher: {msg}");
    std::process::exit(1)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);

    // --add <ruta> [--name <nombre>]: agrega un ejecutable/acceso directo a games.json y sale.
    if let Some(i) = args.iter().position(|a| a == "--add") {
        let Some(path) = args.get(i + 1) else {
            notify("Uso: litelauncher --add <ruta> [--name <nombre>]");
            std::process::exit(2)
        };
        let name = args
            .iter()
            .position(|a| a == "--name")
            .and_then(|j| args.get(j + 1));
        let cfg = platform::config_file();
        match library::custom::add(&cfg, path, name.map(String::as_str)) {
            Ok(n) => notify(&format!("\"{n}\" -> {}", cfg.display())),
            Err(e) => {
                notify(&format!("Error: {e}"));
                std::process::exit(1)
            }
        }
        return;
    }

    if has("--config") {
        notify(&platform::config_file().display().to_string());
        return;
    }

    // --launch "<nombre>": abre un juego por nombre (útil para accesos directos) y sale.
    if let Some(i) = args.iter().position(|a| a == "--launch") {
        let wanted = args
            .get(i + 1)
            .map(|s| s.to_lowercase())
            .unwrap_or_default();
        let games = library::scan_all();
        match games.iter().find(|g| g.name.to_lowercase() == wanted) {
            Some(g) if library::launch(g) => {
                // Dar tiempo a que el proceso hijo arranque antes de salir.
                std::thread::sleep(Duration::from_millis(500));
                return;
            }
            Some(g) => notify(&format!("No se pudo iniciar {}", g.name)),
            None => notify(&format!(
                "No se encontró \"{}\". Usa --list para ver los nombres.",
                args.get(i + 1).map_or("", |s| s)
            )),
        }
        std::process::exit(1)
    }

    if has("--list") {
        for g in library::scan_all() {
            println!("[{}] {} -> {}", g.platform, g.name, g.launch);
        }
        return;
    }

    sdl2::hint::set("SDL_WINDOWS_DPI_AWARENESS", "permonitorv2"); // resolución nativa
    sdl2::hint::set("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "0"); // ignorar el control en juego

    let sdl = sdl2::init().unwrap_or_else(|e| fail(&e));
    let video = sdl.video().unwrap_or_else(|e| fail(&e));
    let gcs = sdl.game_controller().unwrap_or_else(|e| fail(&e));
    let fonts = text::Fonts::load().unwrap_or_else(|e| fail(&e));

    let mut wb = video.window("LiteLauncher", 1280, 720);
    wb.allow_highdpi().position_centered();
    if !has("--windowed") {
        wb.fullscreen_desktop();
    }
    let window = wb.build().unwrap_or_else(|e| fail(&e.to_string()));
    let canvas = match window.into_canvas().accelerated().present_vsync().build() {
        Ok(c) => c,
        Err(sdl2::IntegerOrSdlError::SdlError(_)) | Err(_) => {
            // Sin aceleración (máquinas virtuales, drivers raros): reintentar en software.
            let window = video
                .window("LiteLauncher", 1280, 720)
                .position_centered()
                .build()
                .unwrap_or_else(|e| fail(&e.to_string()));
            window
                .into_canvas()
                .software()
                .build()
                .unwrap_or_else(|e| fail(&e.to_string()))
        }
    };
    sdl.mouse().show_cursor(false);
    let mut pump = sdl.event_pump().unwrap_or_else(|e| fail(&e));

    let tc = canvas.texture_creator();
    let mut app = App {
        names: Vec::new(),
        small: HashMap::new(),
        tc,
        canvas,
        fonts,
        s: i18n::strings(i18n::detect()),
        games: Vec::new(),
        layout_h: 0,
        cache_tile_w: 0,
        sel: 0,
        scroll_row: 0,
        cols: 1,
        dirty: true,
        focused: true,
        running: true,
        held: None,
        stick: None,
        next_repeat: Instant::now(),
        left: (0, 0),
        status: String::new(),
        status_until: None,
    };

    if has("--demo") {
        app.games = demo_games();
        app.names.resize_with(app.games.len(), || None);
    } else {
        app.rescan();
    }

    // --screenshot <archivo.bmp>: dibuja un cuadro y lo guarda (para pruebas sin pantalla).
    if let Some(i) = args.iter().position(|a| a == "--screenshot") {
        let out = args
            .get(i + 1)
            .cloned()
            .unwrap_or_else(|| "litelauncher.bmp".into());
        if let Some(sel) = args
            .iter()
            .position(|a| a == "--select")
            .and_then(|j| args.get(j + 1))
        {
            app.sel = sel.parse().unwrap_or(0);
        }
        if has("--status") {
            app.status = i18n::fill(app.s.launching, "Portal 2");
        }
        app.render();
        let (w, h) = app.canvas.output_size().unwrap_or((1280, 720));
        let pixels = app
            .canvas
            .read_pixels(None, PixelFormatEnum::ARGB8888)
            .unwrap_or_else(|e| fail(&e));
        let mut pixels = pixels;
        let surf =
            sdl2::surface::Surface::from_data(&mut pixels, w, h, w * 4, PixelFormatEnum::ARGB8888)
                .unwrap_or_else(|e| fail(&e));
        surf.save_bmp(&out).unwrap_or_else(|e| fail(&e));
        app.shutdown();
        return;
    }

    app.run(&mut pump, &gcs);
    app.shutdown();
}

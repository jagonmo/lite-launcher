//! LiteLauncher: lightweight full-screen launcher for playing with a controller.
//! It only redraws when something changes or animates, and does nothing while a game has focus.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod adlx;
mod art;
mod artfetch;
mod asus;
mod borderless;
mod bt;
mod buttons;
#[cfg_attr(not(windows), allow(dead_code))]
mod clean;
mod controls;
mod gfx;
mod i18n;
mod input;
mod library;
mod metrics;
mod platform;
mod screen;
mod settings;
mod sound;
mod state;
mod status;

/// Version shown in Settings → About: the Release tag when CI builds one (`v0.9.0`), otherwise
/// the version in Cargo.toml.
pub const VERSION: &str = match option_env!("LITELAUNCHER_VERSION") {
    Some(v) if !v.is_empty() => v,
    _ => env!("CARGO_PKG_VERSION"),
};
mod stores;
mod text;
mod ui;
mod wallpaper;
mod wifi;

use input::InputKind;
use library::{Art, Game, Launch};
use sdl2::controller::{Axis, Button, GameController};
use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::Keycode;
use sdl2::mouse::{MouseButton, MouseUtil};
use sdl2::pixels::PixelFormatEnum;
use sdl2::{EventPump, GameControllerSubsystem};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use ui::{App, Dir, Focus};

const REPEAT_DELAY: Duration = Duration::from_millis(350);
const REPEAT_RATE: Duration = Duration::from_millis(110);
const STICK_ON: i32 = 16000;

/// Custom event to wake the loop from other threads (art loaded, network changed).
struct Wake;

struct Input {
    held: Option<Dir>,
    stick: Option<Dir>,
    next_repeat: Instant,
    left: (i32, i32),
    /// The finger being followed on a touch screen.
    finger: Option<i64>,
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

fn button_dir(b: Button) -> Option<Dir> {
    match b {
        Button::DPadUp => Some(Dir::Up),
        Button::DPadDown => Some(Dir::Down),
        Button::DPadLeft => Some(Dir::Left),
        Button::DPadRight => Some(Dir::Right),
        _ => None,
    }
}

fn press(app: &mut App, inp: &mut Input, d: Dir) {
    app.step(d);
    inp.held = Some(d);
    inp.next_repeat = Instant::now() + REPEAT_DELAY;
}

fn release(inp: &mut Input, d: Option<Dir>) {
    if d.is_some() && inp.held == d {
        inp.held = None;
    }
}

fn update_stick(app: &mut App, inp: &mut Input) {
    let (x, y) = inp.left;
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
    if d == inp.stick {
        return;
    }
    let old = inp.stick;
    release(inp, old);
    inp.stick = d;
    if let Some(d) = d {
        press(app, inp, d);
    }
}

fn add_custom(app: &mut App, path: &str) {
    match library::custom::add(&platform::config_file(), path, None) {
        Ok(name) => {
            app.rescan_now();
            app.set_status(i18n::fill(app.s.added, &name));
        }
        Err(e) => app.set_status(format!("{} ({e})", i18n::fill(app.s.add_failed, path))),
    }
}

type Pads = Vec<(GameController, InputKind)>;

fn open_pad(gcs: &GameControllerSubsystem, index: u32, pads: &mut Pads) -> Option<InputKind> {
    let c = gcs.open(index).ok()?;
    let kind = input::for_device(index, &c.name());
    if pads.iter().all(|(p, _)| p.instance_id() != c.instance_id()) {
        pads.push((c, kind));
    }
    Some(kind)
}

/// Switches the on-screen buttons to the device that was just used.
fn used(app: &mut App, mouse: &MouseUtil, k: InputKind, show_cursor: bool) {
    app.input_seen();
    app.set_input(k);
    mouse.show_cursor(show_cursor);
}

fn pad_kind(pads: &Pads, which: u32) -> InputKind {
    pads.iter()
        .find(|(p, _)| p.instance_id() == which)
        .map_or(InputKind::Generic, |(_, k)| *k)
}

/// Returns false to quit.
fn handle(
    app: &mut App,
    inp: &mut Input,
    e: Event,
    gcs: &GameControllerSubsystem,
    pads: &mut Pads,
    mouse: &MouseUtil,
) -> bool {
    // The hidden panel takes no input; it only keeps track of the controllers.
    if app.asleep()
        && !matches!(
            e,
            Event::Quit { .. }
                | Event::ControllerDeviceAdded { .. }
                | Event::ControllerDeviceRemoved { .. }
        )
    {
        return true;
    }
    // Counted even while unfocused, for the log: it shows whether the controller arrives.
    if matches!(e, Event::ControllerButtonDown { .. }) {
        app.pad_presses += 1;
    }
    match e {
        Event::Quit { .. } => return false,
        Event::Window { win_event, .. } => match win_event {
            WindowEvent::FocusGained => {
                // Back from a game (or just started): refresh in case something changed.
                app.focus_regained();
                app.fit_screen();
                app.rescan();
                app.refresh_stores(&[0, 3000]);
            }
            WindowEvent::FocusLost => {
                app.focus_lost();
                app.touch_cancel();
                inp.finger = None;
                inp.held = None;
                inp.stick = None;
            }
            _ => {
                if app.focused {
                    app.fit_screen();
                }
                app.dirty = true;
            }
        },
        Event::Display { .. } if app.focused => app.fit_screen(),
        Event::ControllerDeviceAdded { which, .. } => {
            if let Some(k) = open_pad(gcs, which, pads) {
                used(app, mouse, k, false); // a newly connected controller becomes the current one
            }
        }
        Event::ControllerDeviceRemoved { which, .. } => {
            pads.retain(|(c, _)| c.instance_id() != which);
            if let Some((_, k)) = pads.last() {
                let k = *k;
                used(app, mouse, k, false);
            } else {
                used(app, mouse, InputKind::Keyboard, false);
            }
        }
        // Dropping an .exe / shortcut on the window adds it to games.json.
        Event::DropFile { filename, .. } => add_custom(app, &filename),
        Event::User { .. } => app.poll_background(),
        Event::RenderTargetsReset { .. } | Event::RenderDeviceReset { .. } => app.graphics_reset(),
        _ if !app.focused => {}
        // Nothing to act on can be seen until the home screen has come in.
        _ if app.booting() => {}
        Event::ControllerButtonDown { button, which, .. } => {
            used(app, mouse, pad_kind(pads, which), false);
            match button {
                Button::A => app.confirm(),
                Button::B => app.back(false),
                Button::Start => app.toggle_settings(),
                Button::Back => app.toggle_panel(),
                Button::LeftShoulder => app.panel_tab(false),
                Button::RightShoulder => app.panel_tab(true),
                Button::Y => app.refresh(),
                Button::X => app.secondary(),
                b => {
                    if let Some(d) = button_dir(b) {
                        press(app, inp, d)
                    }
                }
            }
        }
        Event::ControllerButtonUp { button, .. } => release(inp, button_dir(button)),
        Event::ControllerAxisMotion {
            axis, value, which, ..
        } => {
            match axis {
                Axis::LeftX => inp.left.0 = value as i32,
                Axis::LeftY => inp.left.1 = value as i32,
                _ => return true,
            }
            // Only a clear movement counts as "using the controller" (not stick noise).
            if (value as i32).abs() >= STICK_ON {
                used(app, mouse, pad_kind(pads, which), false);
            }
            update_stick(app, inp);
        }
        Event::MouseMotion {
            x, y, xrel, yrel, ..
        } => {
            // A tiny movement does not count (touchpad jitter, etc.).
            if xrel.abs() + yrel.abs() > 2 || app.input == InputKind::Keyboard {
                used(app, mouse, InputKind::Keyboard, true);
                app.hover(x, y);
            }
        }
        Event::MouseButtonDown {
            mouse_btn: MouseButton::Left,
            x,
            y,
            ..
        } => {
            used(app, mouse, InputKind::Keyboard, true);
            app.click(x, y);
        }
        Event::MouseButtonDown {
            mouse_btn: MouseButton::Right,
            x,
            y,
            ..
        } => {
            used(app, mouse, InputKind::Keyboard, true);
            app.right_click(x, y);
        }
        // Only the first finger counts; its coordinates go from 0 to 1 across the window.
        Event::FingerDown {
            finger_id, x, y, ..
        } if inp.finger.is_none() => {
            used(app, mouse, InputKind::Keyboard, false);
            inp.finger = Some(finger_id);
            let (x, y) = app.window_point(x, y);
            app.touch_down(x, y);
        }
        Event::FingerMotion {
            finger_id, x, y, ..
        } if inp.finger == Some(finger_id) => {
            let (x, y) = app.window_point(x, y);
            app.touch_move(x, y);
        }
        Event::FingerUp {
            finger_id, x, y, ..
        } if inp.finger == Some(finger_id) => {
            inp.finger = None;
            let (x, y) = app.window_point(x, y);
            app.touch_up(x, y);
        }
        Event::MouseWheel { y, .. } if y != 0 => {
            used(app, mouse, InputKind::Keyboard, true);
            app.step(if y > 0 { Dir::Up } else { Dir::Down });
        }
        // While a password is being typed, the physical keyboard writes it.
        Event::TextInput { text, .. } if app.typing() => app.type_text(&text),
        Event::KeyDown {
            keycode: Some(k), ..
        } if app.typing() => {
            used(app, mouse, InputKind::Keyboard, false);
            match k {
                Keycode::Return => app.type_done(),
                Keycode::Backspace => app.type_delete(),
                Keycode::Escape => app.back(false),
                _ => {
                    if matches!(
                        k,
                        Keycode::Up | Keycode::Down | Keycode::Left | Keycode::Right
                    ) {
                        if let Some(d) = key_dir(k) {
                            app.step(d);
                        }
                    }
                }
            }
        }
        Event::KeyDown {
            keycode: Some(k),
            repeat: false,
            ..
        } => {
            used(app, mouse, InputKind::Keyboard, false);
            if let Some(d) = key_dir(k) {
                press(app, inp, d)
            } else if k == Keycode::Return {
                app.confirm()
            } else if k == Keycode::F5 {
                app.refresh()
            } else if k == Keycode::PageUp || k == Keycode::PageDown {
                app.panel_tab(k == Keycode::PageDown)
            } else if k == Keycode::Tab {
                app.toggle_panel()
            } else if k == Keycode::X {
                app.secondary()
            } else if k == Keycode::Escape || k == Keycode::Backspace {
                app.back(k == Keycode::Escape); // Esc on Home opens Settings
            }
        }
        Event::KeyUp {
            keycode: Some(k), ..
        } => release(inp, key_dir(k)),
        _ => {}
    }
    true
}

/// Milliseconds until the next minute change (for the clock).
fn until_next_minute() -> Duration {
    use chrono::Timelike;
    let now = chrono::Local::now();
    let ms = (60 - now.second() as u64) * 1000 - (now.nanosecond() as u64 / 1_000_000).min(999);
    Duration::from_millis(ms.max(50))
}

fn run(app: &mut App, pump: &mut EventPump, gcs: &GameControllerSubsystem, mouse: &MouseUtil) {
    let mut pads: Pads = Vec::new();
    for i in 0..gcs.num_joysticks().unwrap_or(0) {
        if gcs.is_game_controller(i) {
            if let Some(k) = open_pad(gcs, i, &mut pads) {
                app.set_input(k); // if a controller is connected at startup, show its buttons
            }
        }
    }
    let mut inp = Input {
        held: None,
        stick: None,
        next_repeat: Instant::now(),
        left: (0, 0),
        finger: None,
    };
    let mut next_minute = Instant::now() + until_next_minute();
    // LITELAUNCHER_TRACE=1: prints why each frame is redrawn (power-usage diagnostics).
    let trace = std::env::var_os("LITELAUNCHER_TRACE").is_some();
    let started = Instant::now();

    loop {
        app.poll_background();
        if app.overlay_done() || app.quit {
            return;
        }
        if app.asleep() {
            app.doze(Duration::from_millis(100));
            let queued: Vec<Event> = pump.poll_iter().collect();
            for e in queued {
                if !handle(app, &mut inp, e, gcs, &mut pads, mouse) {
                    return;
                }
            }
            continue;
        }
        if (app.focused || app.booting()) && (app.dirty || app.animating) {
            if trace {
                eprintln!(
                    "render t={:.2}: dirty={} animating={} why={:?}",
                    app.boot_start.elapsed().as_secs_f32(),
                    app.dirty,
                    app.animating,
                    app.anim_reason
                );
            }
            app.dirty = false;
            let was_booting = app.booting();
            app.hold_boot(started.elapsed());
            app.render();
            // Something took the focus during startup: ask for it back, once, so the
            // controller works without switching windows by hand.
            if was_booting && !app.booting() && !app.focused {
                app.canvas.window_mut().raise();
            }
        }

        // Wait for the next event. While animating: ~60 fps; otherwise sleep until needed.
        let now = Instant::now();
        let mut timeout = next_minute.saturating_duration_since(now);
        if (app.focused || app.booting()) && app.animating {
            timeout = timeout.min(Duration::from_millis(16));
        }
        if inp.held.is_some() {
            timeout = timeout.min(inp.next_repeat.saturating_duration_since(now));
        }
        if let Some(u) = app.status_until {
            timeout = timeout.min(u.saturating_duration_since(now));
        }
        if let Some(t) = app.next_wake() {
            timeout = timeout.min(t.saturating_duration_since(now));
        }
        if let Some(e) = pump.wait_event_timeout(timeout.as_millis().max(1) as u32) {
            if !handle(app, &mut inp, e, gcs, &mut pads, mouse) {
                return;
            }
            let rest: Vec<Event> = pump.poll_iter().collect();
            for e in rest {
                if !handle(app, &mut inp, e, gcs, &mut pads, mouse) {
                    return;
                }
            }
        }

        let now = Instant::now();
        if let Some(d) = inp.held {
            if now >= inp.next_repeat {
                app.step(d);
                inp.next_repeat = now + REPEAT_RATE;
            }
        }
        if app.status_until.is_some_and(|u| now >= u) {
            app.status.clear();
            app.status_until = None;
            app.dirty = true;
        }
        if now >= next_minute {
            app.tick_clock();
            next_minute = now + until_next_minute();
        }
    }
}

fn demo_games() -> Vec<Game> {
    let names = [
        ("Alan Wake 2", "Epic", 2),
        ("Baldur's Gate 3", "Steam", 0),
        ("Celeste", "Steam", 0),
        ("Death Stranding Director's Cut", "Epic", 0),
        ("Hades", "Steam", 30),
        ("Hollow Knight", "Steam", 0),
        ("Moonlight", "App", 0),
        ("Portal 2", "Steam", 80),
        ("Rocket League", "Epic", 0),
        ("Stardew Valley", "Steam", 0),
        ("The Witcher 3: Wild Hunt – Complete Edition", "Steam", 0),
    ];
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    names
        .into_iter()
        .map(|(n, p, hours_ago)| Game {
            id: format!("demo:{n}"),
            name: n.into(),
            platform: p.into(),
            launch: Launch::Uri(String::new()),
            art: Art::default(),
            last_played: if hours_ago > 0 {
                now - hours_ago * 3600
            } else {
                0
            },
        })
        .collect()
}

/// Message for the command-line options: console and, on Windows, also a window
/// (the release .exe has no console).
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

fn arg_after<'a>(args: &'a [String], flag: &str) -> Option<&'a String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);

    // --add <path> [--name <name>]: adds an executable/shortcut to games.json and exits.
    if has("--add") {
        let Some(path) = arg_after(&args, "--add") else {
            notify("Usage: litelauncher --add <path> [--name <name>]");
            std::process::exit(2)
        };
        let cfg = platform::config_file();
        match library::custom::add(&cfg, path, arg_after(&args, "--name").map(String::as_str)) {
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
    // --launch "<name>": opens a game by name (useful for shortcuts) and exits.
    if has("--launch") {
        let wanted = arg_after(&args, "--launch")
            .map(|s| s.to_lowercase())
            .unwrap_or_default();
        let games = library::scan_all();
        match games.iter().find(|g| g.name.to_lowercase() == wanted) {
            Some(g) if library::launch(g) => {
                std::thread::sleep(Duration::from_millis(500)); // let the child start
                return;
            }
            Some(g) => notify(&format!("Could not start {}", g.name)),
            None => notify(&format!(
                "\"{}\" not found. Use --list to see the names.",
                arg_after(&args, "--launch").map_or("", |s| s)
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

    sdl2::hint::set("SDL_WINDOWS_DPI_AWARENESS", "permonitorv2"); // native resolution
    sdl2::hint::set("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "0"); // ignore the controller while in game
    sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "1"); // smooth scaling (blurred background)
    if cfg!(windows) {
        // SDL's default, Direct3D 9, loses its device to exclusive full screen games.
        sdl2::hint::set("SDL_RENDER_DRIVER", "direct3d11");
    }

    sdl2::hint::set("SDL_FORCE_RAISEWINDOW", "1"); // lets `raise` work on Windows
    sdl2::hint::set("SDL_TOUCH_MOUSE_EVENTS", "0"); // touches are handled as such, to scroll

    // --overlay: this process is only the panel over a game.
    let panel_only = has(ui::OVERLAY_FLAG);
    // --volume-popup <volume> <muted>: only the volume level, over a game.
    let level = arg_after(&args, ui::VOLUME_FLAG).map(|v| {
        let muted = args.last().is_some_and(|m| m == "1");
        (v.parse().unwrap_or(0), muted)
    });
    if panel_only || level.is_some() {
        // The game keeps the focus: read the controller anyway and never take it.
        sdl2::hint::set("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "1");
        sdl2::hint::set("SDL_WINDOW_NO_ACTIVATION_WHEN_SHOWN", "1");
        sdl2::hint::set("SDL_FORCE_RAISEWINDOW", "0");
    }

    // Before there is a window to flash or a sound to play.
    let home = !panel_only && level.is_none() && !has("--windowed") && !has("--size");
    let asked = has(ui::AFTER_GAME_FLAG) || has(platform::FROM_DESKTOP_FLAG);
    if home && !asked && platform::explorer_just_started() {
        buttons::note("desktop: second start ignored");
        return;
    }

    let sdl = sdl2::init().unwrap_or_else(|e| fail(&e));
    let video = sdl.video().unwrap_or_else(|e| fail(&e));
    let gcs = sdl.game_controller().unwrap_or_else(|e| fail(&e));
    let events = sdl.event().unwrap_or_else(|e| fail(&e));
    events
        .register_custom_event::<Wake>()
        .unwrap_or_else(|e| fail(&e));
    let audio = sdl.audio().ok();
    let fonts = text::Fonts::load().unwrap_or_else(|e| fail(&e));
    let settings = settings::load();

    let (ww, wh) = arg_after(&args, "--size")
        .and_then(|s| s.split_once('x'))
        .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))
        .unwrap_or((1280, 720));
    let windowed = has("--windowed") || has("--size");
    let make_window = |fullscreen: bool| {
        let mut wb = video.window("LiteLauncher", ww, wh);
        wb.allow_highdpi().position_centered();
        if fullscreen {
            wb.fullscreen_desktop();
        }
        let mut w = wb.build().unwrap_or_else(|e| fail(&e.to_string()));
        // Window icon (Linux; on Windows the .exe resource provides it too).
        let mut icon = image::load_from_memory(include_bytes!("../assets/icon_64.png"))
            .map(|i| i.to_rgba8())
            .unwrap_or_else(|_| image::RgbaImage::new(1, 1));
        let (iw, ih) = icon.dimensions();
        if let Ok(s) =
            sdl2::surface::Surface::from_data(&mut icon, iw, ih, iw * 4, PixelFormatEnum::ABGR8888)
        {
            w.set_icon(s);
        }
        w
    };
    // Where the panel goes on the screen, and its scale.
    let rect = panel_only.then(|| {
        let screen = video.display_bounds(0).unwrap_or_else(|e| fail(&e));
        let (x, y, w, h, sc) = ui::overlay_rect(screen.width(), screen.height());
        (screen.x() + x, screen.y() + y, w, h, sc)
    });
    let popup = level.map(|_| {
        let screen = video.display_bounds(0).unwrap_or_else(|e| fail(&e));
        let (x, y, w, h, sc) = ui::volume_rect(screen.width(), screen.height());
        (screen.x() + x, screen.y() + y, w, h, sc)
    });
    let window = match rect.or(popup) {
        Some((x, y, w, h, _)) => {
            let mut wb = video.window("LiteGame panel", w, h);
            // The panel waits off screen: a hidden window can still flash while it is
            // created. Showing it moves it to its place.
            let (x, y) = if panel_only { (-32000, -32000) } else { (x, y) };
            wb.allow_highdpi().position(x, y).borderless().hidden();
            wb.build().unwrap_or_else(|e| fail(&e.to_string()))
        }
        None => make_window(!windowed),
    };
    let canvas = match window.into_canvas().accelerated().present_vsync().build() {
        Ok(c) => c,
        // No acceleration (virtual machines, odd drivers): retry in software.
        Err(_) => make_window(false)
            .into_canvas()
            .software()
            .build()
            .unwrap_or_else(|e| fail(&e.to_string())),
    };
    sdl.mouse().show_cursor(false);
    let mut pump = sdl.event_pump().unwrap_or_else(|e| fail(&e));

    // Notifications from other threads.
    let waker = |sender: sdl2::event::EventSender| {
        let s = Mutex::new(sender);
        move || {
            if let Ok(s) = s.lock() {
                let _ = s.push_custom_event(Wake);
            }
        }
    };
    let loader = art::Loader::spawn(2, waker(events.event_sender()));
    let (net_tx, net_rx) = std::sync::mpsc::channel();
    status::spawn_monitor(net_tx, waker(events.event_sender()));

    let s = i18n::strings(i18n::resolve(settings.language));
    let mut app = App::new(canvas, fonts, s, settings, loader, net_rx, audio);
    let wake: std::sync::Arc<dyn Fn() + Send + Sync> =
        std::sync::Arc::new(waker(events.event_sender()));
    if let (Some((.., sc)), Some((volume, muted))) = (popup, level) {
        app.set_stores(Vec::new(), Some(wake));
        app.start_volume_popup(sc, volume, muted);
        app.render();
        app.canvas.window_mut().show();
        app.float_volume_popup();
        app.dirty = true;
        run(&mut app, &mut pump, &gcs, &sdl.mouse());
        return;
    }
    if let Some((.., sc)) = rect {
        app.set_stores(Vec::new(), Some(wake));
        app.start_overlay(sc);
        run(&mut app, &mut pump, &gcs, &sdl.mouse());
        return;
    }
    app.set_stores(stores::detect(), Some(wake));
    app.load_wallpaper();
    if has("--demo") {
        app.set_games(demo_games());
    } else if has("--screenshot") {
        app.rescan_now(); // screenshots navigate right away
    } else {
        app.rescan(); // the scan runs while the boot animation plays
    }
    if !windowed && !has("--demo") && !has("--screenshot") {
        app.apply_on_start(has(platform::FROM_DESKTOP_FLAG));
    }
    if has(ui::AFTER_GAME_FLAG) {
        app.after_game(has(ui::CLOSE_STEAM_FLAG), has(ui::CLOSE_DESKTOP_FLAG));
    }

    // --screenshot <file.bmp> [--at <sec>] [--focus feature|side:N|row:R:C]: one frame and exit.
    if let Some(out) = arg_after(&args, "--screenshot").cloned() {
        if has("--no-boot") {
            app.settings.boot_animation = false;
        }
        app.time_override = Some(
            arg_after(&args, "--at")
                .and_then(|t| t.parse().ok())
                .unwrap_or(10.0),
        );
        if let Some(f) = arg_after(&args, "--focus") {
            let parts: Vec<&str> = f.split(':').collect();
            let n = |i: usize| parts.get(i).and_then(|v| v.parse().ok()).unwrap_or(0);
            let target = match parts[0] {
                "side" => Focus::Side(n(1)),
                "row" => Focus::Row(n(1), n(2)),
                "store" => Focus::Store(n(1)),
                _ => Focus::Feature,
            };
            // Get there by navigating, so scrolling ends up as in real use.
            app.render();
            if let Focus::Row(r, c) = target {
                app.step(Dir::Down);
                for _ in 0..r {
                    app.step(Dir::Down);
                }
                for _ in 0..c + 2 {
                    app.step(Dir::Left);
                }
                for _ in 0..c {
                    app.step(Dir::Right);
                }
            } else if let Focus::Store(i) = target {
                app.step(Dir::Up);
                for _ in 0..i {
                    app.step(Dir::Right);
                }
            } else if let Focus::Side(k) = target {
                app.step(Dir::Right);
                for _ in 0..k {
                    app.step(Dir::Down);
                }
            }
        }
        // --browse [folder]: the add-a-game browser, at the starting places or inside a folder.
        if has("--browse") {
            let dir = arg_after(&args, "--browse").filter(|v| !v.starts_with("--"));
            app.test_browse(dir.map(String::as_str));
        }
        // --show-volume: the level shown when the volume buttons are pressed.
        if has("--show-volume") {
            app.test_show_volume();
        }
        // --panel: the quick panel with sample values.
        if has("--panel") {
            app.test_open_panel();
            match arg_after(&args, "--panel").map(String::as_str) {
                Some("games") => app.panel_tab(true),
                Some("system") => app.panel_tab(false),
                Some("wifi") => app.test_open_wifi(false),
                Some("bt") => app.test_open_bt(),
                Some("keyboard") => app.test_open_wifi(true),
                _ => {}
            }
        }
        if has("--resume") {
            app.test_open_resume();
        }
        if has("--splash") {
            app.test_open_splash();
        }
        // --menu: game menu of the focused card; --arrange: arrange-favorites mode.
        if has("--menu") {
            app.test_open_menu();
        }
        if has("--arrange") {
            app.test_arrange();
            // --moves RRD: steps taken while arranging (L/R/U/D).
            if let Some(m) = arg_after(&args, "--moves") {
                app.test_arrange_moves(m);
            }
        }
        // --net ethernet|wifi:N|wifi-none|wifi-off|airplane|none [--bt on|off]: fixed network icons.
        if let Some(v) = arg_after(&args, "--net") {
            use status::Link;
            let link = match v.as_str() {
                "ethernet" => Link::Ethernet,
                "wifi-none" => Link::WifiDisconnected,
                "wifi-off" => Link::WifiOff,
                "airplane" => Link::Airplane,
                w if w.starts_with("wifi") => Link::Wifi(
                    w.split_once(':')
                        .and_then(|(_, n)| n.parse().ok())
                        .unwrap_or(3),
                ),
                _ => Link::Unknown,
            };
            let bt = arg_after(&args, "--bt").map(|b| b == "on");
            app.force_net(status::Net { link, bt });
        }
        if has("--status") {
            app.set_status(i18n::fill(app.s.launching, "Portal 2"));
        }
        // --settings <section>[:<option>]  (e.g. 0:1 = Appearance, custom hue)
        if let Some(spec) = arg_after(&args, "--settings") {
            app.toggle_settings();
            let mut it = spec.split(':').map(|v| v.parse::<usize>().unwrap_or(0));
            for _ in 0..it.next().unwrap_or(0) {
                app.step(Dir::Down);
            }
            if let Some(i) = it.next() {
                app.step(Dir::Right);
                for _ in 0..i {
                    app.step(Dir::Down);
                }
            }
        }
        app.set_input(match arg_after(&args, "--input").map(String::as_str) {
            Some("ps") => InputKind::PlayStation,
            Some("nintendo") => InputKind::Nintendo,
            Some("generic") => InputKind::Generic,
            Some("keyboard") => InputKind::Keyboard,
            _ => InputKind::Xbox,
        });
        // --store-running N  shows store N as running.
        if let Some(i) = arg_after(&args, "--store-running").and_then(|v| v.parse().ok()) {
            app.set_store_running(i, true);
        }
        // --hover x:y  simulates the mouse pointer at that position.
        if let Some((hx, hy)) = arg_after(&args, "--hover").and_then(|v| v.split_once(':')) {
            app.set_input(InputKind::Keyboard);
            app.render();
            app.hover(hx.parse().unwrap_or(0), hy.parse().unwrap_or(0));
        }
        // Wait for the art to load and for scrolling to finish.
        let start = Instant::now();
        for _ in 0..240 {
            app.poll_background();
            app.render();
            if app.pending_loads() == 0 && !app.animating {
                break;
            }
            if app.pending_loads() > 0 {
                app.wait_one_load(Duration::from_millis(50));
            }
            if start.elapsed() > Duration::from_secs(15) {
                break;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        app.render();
        let (w, h) = app.canvas.output_size().unwrap_or((1280, 720));
        let mut pixels = app
            .canvas
            .read_pixels(None, PixelFormatEnum::ARGB8888)
            .unwrap_or_else(|e| fail(&e));
        let surf =
            sdl2::surface::Surface::from_data(&mut pixels, w, h, w * 4, PixelFormatEnum::ARGB8888)
                .unwrap_or_else(|e| fail(&e));
        surf.save_bmp(&out).unwrap_or_else(|e| fail(&e));
        app.shutdown();
        return;
    }

    app.boot_start = Instant::now();
    let mouse = sdl.mouse();
    run(&mut app, &mut pump, &gcs, &mouse);
    app.shutdown();
}

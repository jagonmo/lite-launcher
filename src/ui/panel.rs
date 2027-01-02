//! Quick panel (View / Select button, Tab, or a tap on the status icons): volume, brightness,
//! Wi-Fi, Bluetooth and power, without leaving the launcher.

use super::*;
use crate::asus;
use crate::controls::{self, Cmd, Mode, Output, State};
use crate::metrics::{self, CpuTimes, Sample};

pub(super) const PANEL_W: f32 = 640.0;
/// The panel floats: its distance to the screen edges, and to the bottom above the footer hints.
const PANEL_GAP: (f32, f32) = (24.0, 96.0);
const PANEL_BG: Rgb = (18, 20, 28);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Row {
    Volume,
    Output,
    Brightness,
    Performance,
    Resolution,
    Refresh,
    Wifi,
    Bluetooth,
    Console,
    Power,
    Reference,
    ClearLog,
}

/// The panel's pages, changed with the shoulder buttons.
const TABS: [&[Row]; 4] = [
    &[
        Row::Volume,
        Row::Output,
        Row::Brightness,
        Row::Wifi,
        Row::Bluetooth,
    ],
    &[Row::Performance, Row::Resolution, Row::Refresh],
    &[Row::Console, Row::Power, Row::Reference],
    // Only in developer mode.
    &[Row::ClearLog],
];
const SYSTEM_TAB: usize = 2;
const DEBUG_TAB: usize = 3;
/// Log lines on the Debug page: as many as read well in one photo.
const LOG_LINES: usize = 16;

fn tab_count(dev_mode: bool) -> usize {
    if dev_mode {
        TABS.len()
    } else {
        DEBUG_TAB
    }
}

/// The commit this was built from, to know from a photo which version is running.
fn build() -> &'static str {
    option_env!("GITHUB_SHA")
        .and_then(|s| s.get(..7))
        .unwrap_or("dev")
}

/// What the power row can do, chosen with left and right.
const POWER: [Cmd; 3] = [Cmd::Sleep, Cmd::Restart, Cmd::Shutdown];

pub(super) struct Panel {
    pub(super) tab: usize,
    pub(super) sel: usize,
    opened: Instant,
    /// Restart, shut down and console mode ask for a second press.
    armed: bool,
    /// Choice on the power row.
    pub(super) power: usize,
    /// Readings of the system, renewed every `SAMPLE_EVERY` while the panel is open.
    now: Option<Sample>,
    cpu: Option<u8>,
    cpu_before: Option<CpuTimes>,
    reference: Option<Sample>,
    sampled: Instant,
    /// When the volume was last asked for.
    heard: Instant,
    /// The last lines of `buttons.log`, read when the Debug page is shown.
    log: Vec<String>,
}

const SAMPLE_EVERY: Duration = Duration::from_secs(2);
const VOLUME_EVERY: Duration = Duration::from_millis(300);

/// Where the reference reading is kept, so it survives restarts.
fn reference_file() -> std::path::PathBuf {
    crate::platform::config_dir_in_use().join("metrics.json")
}

impl Panel {
    fn new(opened: Instant) -> Panel {
        Panel {
            tab: 0,
            sel: 0,
            opened,
            armed: false,
            power: 0,
            now: metrics::sample(),
            cpu: None,
            cpu_before: metrics::cpu_times(),
            reference: metrics::load(&reference_file()),
            log: Vec::new(),
            sampled: Instant::now(),
            heard: Instant::now(),
        }
    }
}

/// Next slider value: steps of `step`, never below `min`.
fn slide(value: u8, up: bool, step: u8, min: u8) -> u8 {
    if up {
        value.saturating_add(step).min(100)
    } else {
        value.saturating_sub(step).max(min)
    }
}

/// Next or previous position in a list of `len`, going around.
fn cycle(i: usize, len: usize, forward: bool) -> usize {
    match (len, forward) {
        (0, _) => 0,
        (_, true) => (i + 1) % len,
        (_, false) => (i + len - 1) % len,
    }
}

/// Where the bar of a slider starts and how wide it is, as fractions of the row.
const BAR: (f32, f32) = (0.40, 0.44);

impl App {
    pub fn toggle_panel(&mut self) {
        if self.splash.is_some() {
            return;
        }
        if self.panel.is_some() {
            self.close_panel();
            return;
        }
        if self.screen != Screen::Home || self.arranging.is_some() || self.booting() {
            return;
        }
        self.menu = None;
        self.open_panel();
    }

    pub(super) fn open_panel(&mut self) {
        self.mouse_away = false;
        self.panel = Some(Panel::new(Instant::now()));
        self.send_control(Cmd::Refresh);
        self.dirty = true;
    }

    pub(super) fn close_panel(&mut self) {
        self.wifi = None;
        self.bt = None;
        if self.panel.take().is_some() {
            self.dirty = true;
        }
    }

    /// Full-screen start: apply the chosen performance mode and, with "start in console
    /// mode" on or when opened with the desktop's shortcut, close the desktop.
    pub fn apply_on_start(&mut self, from_desktop: bool) {
        self.listen_buttons();
        if cfg!(windows) {
            self.start_panel_process();
        }
        if let Some(mode) = self.settings.performance {
            self.send_control(Cmd::Performance(mode));
        }
        if self.settings.console_on_start || from_desktop {
            self.send_control(Cmd::Console(true));
            self.sweep();
        }
    }

    /// Closes what a game does not need, if wanted.
    pub(super) fn sweep(&mut self) {
        if self.settings.auto_clean {
            self.send_control(Cmd::Sweep);
        }
    }

    /// For `--screenshot --panel`: sample values, without touching the system.
    pub fn test_open_panel(&mut self) {
        self.panel = Some(Panel::new(Instant::now() - Duration::from_secs(1)));
        self.battery.get_or_insert(status::Battery {
            percent: 85,
            charging: false,
        });
        self.controls = State {
            volume_presses: 0,
            volume: Some(65),
            muted: false,
            brightness: Some(40),
            wifi: Some(true),
            bt: Some(false),
            outputs: vec![Output {
                id: String::new(),
                name: "Speakers (Realtek High Definition Audio)".into(),
            }],
            output: 0,
            modes: vec![Mode {
                width: 1920,
                height: 1080,
                hz: 120,
            }],
            mode: Some(Mode {
                width: 1920,
                height: 1080,
                hz: 120,
            }),
            console: Some(false),
            at_desktop: false,
            performance: Some(true),
        };
    }

    /// When the panel wants its next reading.
    pub(super) fn panel_wake(&self) -> Option<Instant> {
        self.panel
            .as_ref()
            .map(|p| (p.sampled + SAMPLE_EVERY).min(p.heard + VOLUME_EVERY))
    }

    pub(super) fn poll_metrics(&mut self) {
        let Some(p) = self.panel.as_mut() else { return };
        if p.heard.elapsed() >= VOLUME_EVERY {
            p.heard = Instant::now();
            // No worker (screenshots): nothing to ask.
            if let Some(tx) = &self.control_tx {
                let _ = tx.send(Cmd::ReadVolume);
            }
        }
        if p.sampled.elapsed() < SAMPLE_EVERY {
            return;
        }
        let cpu = metrics::cpu_times();
        p.cpu = p
            .cpu_before
            .zip(cpu)
            .and_then(|(a, b)| metrics::cpu_percent(a, b));
        p.cpu_before = cpu;
        p.now = metrics::sample();
        p.sampled = Instant::now();
        self.dirty = true;
    }

    fn save_reference(&mut self) {
        let Some(p) = self.panel.as_mut() else { return };
        let Some(now) = p.now else { return };
        match metrics::save(&reference_file(), now) {
            Ok(()) => p.reference = Some(now),
            Err(e) => self.set_status(format!("metrics.json: {e}")),
        }
    }

    pub(super) fn send_control(&mut self, cmd: Cmd) {
        if self.control_tx.is_none() {
            let Some(wake) = self.wake.clone() else {
                return;
            };
            self.control_tx = Some(controls::spawn(self.control_ch.0.clone(), move || wake()));
        }
        if let Some(tx) = &self.control_tx {
            let _ = tx.send(cmd);
        }
    }

    pub(super) fn poll_controls(&mut self) {
        while let Ok(st) = self.control_ch.1.try_recv() {
            self.dirty |= self.controls != st;
            let pressed = st.volume_presses != self.controls.volume_presses;
            self.controls = st;
            if self.controls.at_desktop {
                // As on SteamOS: nothing stays behind; the desktop has a shortcut to return.
                crate::buttons::note("desktop: closing the launcher");
                self.quit = true;
            }
            if let (true, Some(v)) = (pressed, self.controls.volume) {
                self.show_volume(v, self.controls.muted);
            }
        }
    }

    pub(super) fn panel_step(&mut self, d: Dir) {
        if self.wifi.is_some() {
            return self.wifi_step(d);
        }
        if self.bt.is_some() {
            return self.bt_step(d);
        }
        let Some(p) = self.panel.as_mut() else { return };
        match d {
            Dir::Up => p.sel = p.sel.saturating_sub(1),
            Dir::Down => p.sel = (p.sel + 1).min(TABS[p.tab].len() - 1),
            Dir::Left | Dir::Right => {
                let row = TABS[p.tab][p.sel];
                let up = d == Dir::Right;
                match row {
                    Row::Output => self.switch_output(up),
                    Row::Performance => self.pick_performance(up),
                    Row::Resolution | Row::Refresh => self.pick_mode(row, up),
                    Row::Power => {
                        p.power = cycle(p.power, POWER.len(), up);
                        p.armed = false;
                        self.dirty = true;
                    }
                    Row::Wifi if up => self.open_wifi(),
                    Row::Bluetooth if up => self.open_bt(),
                    Row::Volume => {
                        if let Some(v) = self.controls.volume {
                            self.set_level(row, slide(v, up, 5, 0));
                        }
                    }
                    Row::Brightness => {
                        if let Some(v) = self.controls.brightness {
                            // Never fully dark: the panel must stay readable.
                            self.set_level(row, slide(v, up, 10, 10));
                        }
                    }
                    _ => {}
                }
                return;
            }
        }
        p.armed = false;
        self.dirty = true;
    }

    /// Chooses the performance mode; the first choice leaves the system's alone.
    fn pick_performance(&mut self, forward: bool) {
        if self.controls.performance == Some(false) {
            return;
        }
        let i = self
            .settings
            .performance
            .and_then(|m| asus::MODES.iter().position(|&o| o == m))
            .map_or(0, |i| i + 1);
        let i = cycle(i, asus::MODES.len() + 1, forward);
        self.settings.performance = i.checked_sub(1).map(|i| asus::MODES[i]);
        if let Some(mode) = self.settings.performance {
            self.send_control(Cmd::Performance(mode));
        }
        if let Err(e) = crate::settings::save(&self.settings) {
            self.set_status(e);
        }
        self.dirty = true;
    }

    /// Chooses the resolution or refresh rate for games; the first choice is "native".
    fn pick_mode(&mut self, row: Row, forward: bool) {
        let modes = &self.controls.modes;
        let size = self.settings.game_resolution;
        if row == Row::Resolution {
            let all = controls::resolutions(modes);
            let i = size
                .and_then(|s| all.iter().position(|&r| r == s))
                .map_or(0, |i| i + 1);
            let i = cycle(i, all.len() + 1, forward);
            self.settings.game_resolution = i.checked_sub(1).map(|i| all[i]);
        } else {
            let now = self.controls.mode.map(|m| (m.width, m.height));
            let all = size
                .or(now)
                .map_or(Vec::new(), |s| controls::rates(modes, s));
            let i = self
                .settings
                .game_refresh
                .and_then(|h| all.iter().position(|&r| r == h))
                .map_or(0, |i| i + 1);
            let i = cycle(i, all.len() + 1, forward);
            self.settings.game_refresh = i.checked_sub(1).map(|i| all[i]);
        }
        if let Err(e) = crate::settings::save(&self.settings) {
            self.set_status(e);
        }
        self.dirty = true;
    }

    /// Switches the screen to what games should use, if anything was chosen.
    pub(super) fn apply_game_display(&mut self) -> bool {
        let (size, hz) = (self.settings.game_resolution, self.settings.game_refresh);
        let any = size.is_some() || hz.is_some();
        if any {
            self.send_control(Cmd::GameDisplay { size, hz });
        }
        any
    }

    pub(super) fn restore_display(&mut self) {
        self.send_control(Cmd::NativeDisplay);
    }

    fn switch_output(&mut self, forward: bool) {
        let n = self.controls.outputs.len();
        if n > 1 {
            self.controls.output = cycle(self.controls.output, n, forward);
            self.send_control(Cmd::Output(self.controls.output));
            self.dirty = true;
        }
    }

    /// A dark rim around a switch on the selected row, or the accent one vanishes in it.
    fn toggle_rim(&mut self, right: f32, y: f32, rh: f32, sc: f32) {
        let (w, h) = ((92.0 * sc).round(), (54.0 * sc).round());
        let k = self.shape(format!("pill:{w:.0}x{h:.0}"), || {
            gfx::round_rect(w as u32, h as u32, h / 2.0)
        });
        let (x, y) = (right - w + 4.0 * sc, y + (rh - h) / 2.0);
        self.draw_shape(&k, x, y, w, h, 1.0, PANEL_BG);
    }

    /// The floating panel: a rounded card with a soft shadow.
    fn draw_card(&mut self, x: f32, y: f32, w: f32, h: f32, sc: f32, a: f32) {
        let (w, h) = (w.round(), h.round());
        let key = format!("rr:{w:.0}x{h:.0}:card");
        let k = self.shape(key, || gfx::round_rect(w as u32, h as u32, 28.0 * sc));
        for d in [12.0, 6.0] {
            let d = d * sc;
            self.draw_shape(&k, x - d / 2.0, y, w + d, h + d, a * 0.22, (0, 0, 0));
        }
        self.draw_shape(&k, x, y, w, h, a * 0.98, PANEL_BG);
    }

    /// The accent box behind the selected entry.
    pub(super) fn highlight(&mut self, x: f32, y: f32, w: f32, h: f32, sc: f32) {
        let k = self.shape(format!("rr:{w:.0}x{h:.0}:panel"), || {
            gfx::round_rect(w as u32, h as u32, 14.0 * sc)
        });
        let acc = self.settings.accent;
        self.draw_shape(&k, x, y, w, h, 1.0, acc);
    }

    /// `text` shortened with an ellipsis until it fits in `max` pixels.
    pub(super) fn fit(&mut self, text: &str, px: f32, max: f32) -> String {
        let mut out = text.to_string();
        let mut chars = text.chars().count();
        while chars > 1 && self.text_size(&out, px, false).0 > max {
            chars -= 1;
            out = text.chars().take(chars).collect::<String>() + "…";
        }
        out
    }

    fn set_level(&mut self, row: Row, v: u8) {
        if row == Row::Volume {
            if self.controls.muted {
                self.controls.muted = false;
                self.send_control(Cmd::Mute(false));
            }
            self.controls.volume = Some(v);
            self.send_control(Cmd::Volume(v));
        } else {
            self.controls.brightness = Some(v);
            self.send_control(Cmd::Brightness(v));
        }
        self.dirty = true;
    }

    /// Shoulder buttons: the previous or next page.
    pub fn panel_tab(&mut self, forward: bool) {
        if let Some(p) = self.panel.as_ref() {
            let tab = cycle(p.tab, tab_count(self.settings.dev_mode), forward);
            let before = self.snapshot();
            self.show_tab(tab);
            self.feedback(before);
        }
    }

    pub(super) fn show_tab(&mut self, tab: usize) {
        if self.wifi.is_some() || self.bt.is_some() {
            return;
        }
        let last = tab_count(self.settings.dev_mode) - 1;
        if let Some(p) = self.panel.as_mut() {
            p.tab = tab.min(last);
            if p.tab == DEBUG_TAB {
                p.log = crate::buttons::recent(LOG_LINES);
            }
            p.sel = 0;
            p.armed = false;
            self.dirty = true;
        }
    }

    pub(super) fn panel_confirm(&mut self) {
        if self.bt.is_some() {
            return self.bt_confirm();
        }
        if self.wifi.is_some() {
            return self.wifi_confirm();
        }
        let Some(p) = self.panel.as_mut() else { return };
        let row = TABS[p.tab][p.sel];
        let armed = std::mem::replace(&mut p.armed, false);
        self.dirty = true;
        match row {
            Row::ClearLog => {
                crate::buttons::clear();
                p.log.clear();
            }
            Row::Volume => {
                if self.controls.volume.is_some() {
                    self.controls.muted = !self.controls.muted;
                    self.send_control(Cmd::Mute(self.controls.muted));
                }
            }
            Row::Brightness => {}
            Row::Output => self.switch_output(true),
            Row::Wifi => {
                if let Some(on) = self.controls.wifi {
                    self.controls.wifi = Some(!on);
                    self.send_control(Cmd::Wifi(!on));
                }
            }
            Row::Bluetooth => {
                if let Some(on) = self.controls.bt {
                    self.controls.bt = Some(!on);
                    self.send_control(Cmd::Bluetooth(!on));
                }
            }
            Row::Reference => self.save_reference(),
            Row::Resolution | Row::Refresh => self.pick_mode(row, true),
            Row::Performance => self.pick_performance(true),
            Row::Console => match self.controls.console {
                // In console mode this leaves for the desktop, out of the way.
                Some(true) => {
                    self.close_panel();
                    self.send_control(Cmd::Console(false));
                    self.controls.console = Some(false);
                    self.canvas.window_mut().minimize();
                }
                // Closing the desktop asks twice.
                Some(false) if !armed => self.arm(),
                Some(false) => {
                    self.controls.console = Some(true);
                    self.send_control(Cmd::Console(true));
                }
                None => {}
            },
            Row::Power => {
                let cmd = self.panel.as_ref().map_or(Cmd::Sleep, |p| POWER[p.power]);
                if armed || cmd == Cmd::Sleep {
                    self.close_panel();
                    self.send_control(cmd);
                } else {
                    self.arm();
                }
            }
        }
    }

    fn arm(&mut self) {
        if let Some(p) = self.panel.as_mut() {
            p.armed = true;
        }
    }

    pub(super) fn panel_hover(&mut self, i: usize) {
        if self.wifi.is_some() {
            return self.wifi_hover(i);
        }
        if self.bt.is_some() {
            return self.bt_hover(i);
        }
        if let Some(p) = self.panel.as_mut() {
            if p.sel != i && i < TABS[p.tab].len() {
                p.sel = i;
                p.armed = false;
                self.dirty = true;
            }
        }
    }

    /// Click or tap on row `i`; `at` is the horizontal position within it (0 to 1).
    pub(super) fn panel_click(&mut self, i: usize, at: f32) {
        self.panel_hover(i);
        if self.bt.is_some() {
            return self.bt_confirm();
        }
        if self.wifi.is_some() {
            return self.wifi_confirm();
        }
        let Some(&row) = self.panel.as_ref().and_then(|p| TABS[p.tab].get(i)) else {
            return;
        };
        // The switch toggles; the rest of a radio's row opens its list.
        if row == Row::Wifi && at < 0.8 {
            return self.open_wifi();
        }
        if row == Row::Bluetooth && at < 0.8 {
            return self.open_bt();
        }
        // Touch has no left and right: tapping the value changes it, the name applies it.
        if matches!(
            row,
            Row::Performance | Row::Resolution | Row::Refresh | Row::Power
        ) && at >= 0.55
        {
            return self.panel_step(Dir::Right);
        }
        let level = match row {
            Row::Volume => self.controls.volume.map(|_| 0),
            Row::Brightness => self.controls.brightness.map(|_| 10),
            _ => None,
        };
        match level {
            // On the bar: set that value. Elsewhere on the row: the usual action.
            Some(min) if at >= BAR.0 - 0.03 => {
                let v = ((at - BAR.0) / BAR.1 * 100.0).clamp(0.0, 100.0).round() as u8;
                self.set_level(row, v.max(min));
            }
            _ => self.panel_confirm(),
        }
    }

    /// What left and right do on the selected row, for the footer.
    pub(super) fn panel_adjust_label(&self) -> Option<&'static str> {
        let p = self.panel.as_ref()?;
        if self.wifi.is_some() || self.bt.is_some() || self.mouse_away {
            return None;
        }
        match TABS[p.tab][p.sel] {
            Row::Wifi => Some(self.s.networks),
            Row::Bluetooth => Some(self.s.devices),
            Row::Volume
            | Row::Output
            | Row::Brightness
            | Row::Performance
            | Row::Resolution
            | Row::Refresh
            | Row::Power => Some(self.s.change),
            _ => None,
        }
    }

    pub(super) fn draw_panel(&mut self, l: &Lay) {
        let Some(p) = self.panel.as_ref() else { return };
        let (tab, sel, armed, opened) = (p.tab, p.sel, p.armed, p.opened);
        let power = p.power;
        let sc = l.sc;
        let s = self.s;
        let acc = self.settings.accent;
        let st = self.controls.clone();
        let t = clamp01(opened.elapsed().as_secs_f32() / 0.18);
        if t < 1.0 {
            self.animating = true;
            self.anim_reason = "panel";
        }
        let te = ease_out(t);

        let w = PANEL_W * sc;
        let (x0, top, height) = if self.overlay.is_some() {
            // Over a game the window is the card itself.
            (0.0, 0.0, l.h)
        } else {
            fill(&mut self.canvas, 0.0, 0.0, l.w, l.h, BG, 0.55 * te);
            let (gap, bottom) = (PANEL_GAP.0 * sc, PANEL_GAP.1 * sc);
            // Fades in while sliding the last bit into place.
            let x0 = (l.w - w - gap + 48.0 * sc * (1.0 - te)).round();
            (x0, gap, l.h - gap - bottom)
        };
        self.draw_card(x0, top, w, height, sc, te);
        if self.wifi.is_some() {
            return self.draw_wifi(x0, w, sc);
        }
        if self.bt.is_some() {
            return self.draw_bt(x0, w, sc);
        }
        let pad = 48.0 * sc;
        // The panel covers the top bar, so it shows the time and battery itself.
        let cy = top + 48.0 * sc;
        let clock = self.clock.clone();
        let (_, th) = self.text_size(&clock, 34.0 * sc, true);
        self.draw_text(
            &clock,
            34.0 * sc,
            true,
            None,
            x0 + pad,
            cy - th / 2.0,
            WHITE,
            1.0,
        );
        self.draw_battery(x0 + w - pad, cy, sc, 1.0);
        self.draw_tabs(tab, x0 + pad, top + 90.0 * sc, w - 2.0 * pad, sc);

        let mut y = top + 172.0 * sc;
        let (rh, rx, rw) = (64.0 * sc, x0 + pad - 16.0 * sc, w - 2.0 * pad + 32.0 * sc);
        for (i, &row) in TABS[tab].iter().enumerate() {
            if row == Row::Reference {
                y += 10.0 * sc;
                fill(
                    &mut self.canvas,
                    x0 + pad,
                    y,
                    w - 2.0 * pad,
                    (2.0 * sc).max(1.0),
                    (60, 66, 84),
                    1.0,
                );
                y += 12.0 * sc;
            }
            let on = i == sel && !self.mouse_away;
            if on {
                self.highlight(rx, y, rw, rh, sc);
            }
            let (label, level) = match row {
                Row::Volume => (s.volume, st.volume),
                Row::Output => (s.audio_output, None),
                Row::Brightness => (s.brightness, st.brightness),
                Row::Wifi => ("Wi-Fi  ›", None),
                Row::Bluetooth => ("Bluetooth  ›", None),
                Row::Performance => (s.performance, None),
                Row::Resolution => (s.resolution, None),
                Row::Refresh => (s.refresh_rate, None),
                Row::Console | Row::Power if armed && i == sel => (s.press_again, None),
                Row::Console if st.console == Some(false) => (s.console_mode, None),
                Row::Console => (s.desktop_mode, None),
                Row::Power => (s.power, None),
                Row::Reference => (s.save_reference, None),
                Row::ClearLog => (s.clear_log, None),
            };
            let (_, th) = self.text_size(label, 30.0 * sc, true);
            let ty = y + (rh - th) / 2.0;
            self.draw_text(label, 30.0 * sc, on, None, rx + 24.0 * sc, ty, WHITE, 1.0);
            let value = match row {
                Row::Performance => Some(match self.settings.performance {
                    _ if st.performance == Some(false) => s.not_available.to_string(),
                    Some(asus::Mode::Silent) => format!("‹ {} ›", s.silent),
                    Some(asus::Mode::Balanced) => format!("‹ {} ›", s.balanced),
                    Some(asus::Mode::Turbo) => "‹ Turbo ›".into(),
                    None => format!("‹ {} ›", s.unchanged),
                }),
                Row::Resolution => Some(match self.settings.game_resolution {
                    Some((w, h)) => format!("‹ {w}×{h} ›"),
                    None => format!("‹ {} ›", s.native),
                }),
                Row::Refresh => Some(match self.settings.game_refresh {
                    Some(hz) => format!("‹ {hz} Hz ›"),
                    None => format!("‹ {} ›", s.native),
                }),
                Row::Power => {
                    let name = match POWER[power] {
                        Cmd::Restart => s.restart,
                        Cmd::Shutdown => s.shut_down,
                        _ => s.sleep,
                    };
                    Some(format!("‹ {name} ›"))
                }
                Row::Output => {
                    let name = st.outputs.get(st.output).map_or("…", |o| o.name.as_str());
                    // Whatever the label leaves free.
                    let free = rw - self.text_size(label, 30.0 * sc, true).0 - 80.0 * sc;
                    Some(self.fit(name, 26.0 * sc, free))
                }
                Row::Volume if st.muted => Some(s.muted.to_string()),
                Row::Volume | Row::Brightness => {
                    Some(level.map_or("…".into(), |v| format!("{v}%")))
                }
                // Radios are switches; "…" until the state is known.
                Row::Wifi | Row::Bluetooth => {
                    let state = if row == Row::Wifi { st.wifi } else { st.bt };
                    match state {
                        Some(v) => {
                            let right = rx + rw - 24.0 * sc;
                            if on {
                                self.toggle_rim(right, y, rh, sc);
                            }
                            self.draw_toggle(right, y + rh / 2.0, v, sc, 1.0);
                            None
                        }
                        None => Some("…".into()),
                    }
                }
                _ => None,
            };
            if let Some(v) = level {
                let (bx, bw, bh) = (rx + rw * BAR.0, rw * BAR.1, 10.0 * sc);
                let by = y + (rh - bh) / 2.0;
                fill(&mut self.canvas, bx, by, bw, bh, (60, 66, 84), 1.0);
                let col = if on { WHITE } else { acc };
                if !(row == Row::Volume && st.muted) {
                    fill(
                        &mut self.canvas,
                        bx,
                        by,
                        bw * f32::from(v) / 100.0,
                        bh,
                        col,
                        1.0,
                    );
                }
            }
            if let Some(v) = value {
                let (vw, vh) = self.text_size(&v, 26.0 * sc, false);
                self.draw_text(
                    &v,
                    26.0 * sc,
                    false,
                    None,
                    rx + rw - 24.0 * sc - vw,
                    y + (rh - vh) / 2.0,
                    if on { WHITE } else { SOFT },
                    1.0,
                );
            }
            self.hits.push((Hit::PanelRow(i), (rx, y, rw, rh)));
            y += rh + 4.0 * sc;
        }
        if tab == SYSTEM_TAB {
            self.draw_metrics(x0 + pad, y + 8.0 * sc, sc);
        } else if tab == DEBUG_TAB {
            self.draw_log(x0 + pad, y + 12.0 * sc, w - 2.0 * pad, sc);
        }
    }

    /// The page names between the two shoulder buttons that change them.
    fn draw_tabs(&mut self, tab: usize, x: f32, y: f32, w: f32, sc: f32) {
        let s = self.s;
        let names = [s.tab_general, s.tab_games, s.tab_system, s.tab_debug];
        let names = &names[..tab_count(self.settings.dev_mode)];
        let (h, side) = (52.0 * sc, 56.0 * sc);
        let each = (w - 2.0 * side) / names.len() as f32;
        for (label, at) in [("LB", x), ("RB", x + w - side)] {
            let (tw, th) = self.text_size(label, 22.0 * sc, true);
            let (tx, ty) = (at + (side - tw) / 2.0, y + (h - th) / 2.0);
            self.draw_text(label, 22.0 * sc, true, None, tx, ty, SOFT, 1.0);
        }
        for (i, &name) in names.iter().enumerate() {
            let tx = x + side + each * i as f32;
            if i == tab {
                self.highlight(tx.round(), y, each.round(), h, sc);
            }
            let (tw, th) = self.text_size(name, 26.0 * sc, i == tab);
            self.draw_text(
                name,
                26.0 * sc,
                i == tab,
                None,
                tx + (each - tw) / 2.0,
                y + (h - th) / 2.0,
                if i == tab { WHITE } else { SOFT },
                1.0,
            );
            self.hits.push((Hit::PanelTab(i), (tx, y, each, h)));
        }
    }
}

impl App {
    /// The current reading and, below it, how it differs from the saved one.
    fn draw_metrics(&mut self, x: f32, y: f32, sc: f32) {
        let Some(p) = self.panel.as_ref() else { return };
        let (now, cpu, reference) = (p.now, p.cpu, p.reference);
        let Some(now) = now else { return };
        let s = self.s;
        let cpu = cpu.map_or("…".into(), |c| format!("{c}%"));
        let line = format!(
            "RAM {:.1} / {:.1} GB ({}%) · CPU {cpu} · {} {}",
            metrics::gb(now.used),
            metrics::gb(now.total),
            now.used * 100 / now.total.max(1),
            now.processes,
            s.processes
        );
        self.draw_text(&line, 22.0 * sc, false, None, x, y, WHITE, 1.0);
        let line = match reference {
            Some(r) => format!(
                "{}: {:.1} GB, {} {} ({:+.1} GB, {:+})",
                s.reference,
                metrics::gb(r.used),
                r.processes,
                s.processes,
                metrics::gb(now.used) - metrics::gb(r.used),
                i64::from(now.processes) - i64::from(r.processes),
            ),
            None => s.no_reference.to_string(),
        };
        self.draw_text(&line, 22.0 * sc, false, None, x, y + 36.0 * sc, SOFT, 1.0);
    }

    /// The buttons seen and the latest log lines.
    fn draw_log(&mut self, x: f32, y: f32, w: f32, sc: f32) {
        let s = self.s;
        let mut lines = self.panel.as_ref().map_or(Vec::new(), |p| p.log.clone());
        // The panel over a game is another process, which does not listen to the buttons.
        if self.overlay.is_none() {
            let (devices, last) = crate::buttons::seen();
            lines.insert(
                0,
                format!(
                    "{}: {devices} · {}: {} · {}",
                    s.asus_buttons,
                    s.last_code,
                    last.map_or("—".into(), |c| c.to_string()),
                    build(),
                ),
            );
        }
        for (i, line) in lines.iter().enumerate() {
            let line = self.fit(line, 21.0 * sc, w);
            let y = y + 32.0 * sc * i as f32;
            self.draw_text(&line, 21.0 * sc, false, None, x, y, WHITE, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_steps() {
        assert_eq!(slide(98, true, 5, 0), 100);
        assert_eq!(slide(3, false, 5, 0), 0);
        assert_eq!(slide(15, false, 10, 10), 10);
    }

    #[test]
    fn outputs_go_around() {
        assert_eq!(cycle(2, 3, true), 0);
        assert_eq!(cycle(0, 3, false), 2);
        assert_eq!(cycle(0, 0, true), 0);
    }
}

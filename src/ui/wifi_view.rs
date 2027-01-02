//! The Wi-Fi page of the quick panel: the list of networks and the password keyboard.

use super::keyboard::{Key, Keyboard};
use super::*;
use crate::wifi::{self, Cmd, Error, Msg, Network, Security};

/// Networks visible at once.
const VISIBLE: usize = 10;
/// Shortest WPA passphrase.
const MIN_LEN: usize = 8;

#[derive(Default)]
pub(super) struct WifiPage {
    list: Vec<Network>,
    error: Option<Error>,
    scanning: bool,
    pub(super) sel: usize,
    /// Name of the network being joined.
    joining: Option<String>,
    failed: bool,
    /// Typing the password of the network at `sel` (its name and protection).
    keyboard: Option<(String, Security, Keyboard)>,
}

impl WifiPage {
    fn set_list(&mut self, list: Vec<Network>) {
        // Keep the same network selected when the order changes.
        let name = self.list.get(self.sel).map(|n| n.ssid.clone());
        self.list = list;
        self.sel = name
            .and_then(|n| self.list.iter().position(|x| x.ssid == n))
            .unwrap_or(0);
    }
}

impl App {
    pub(super) fn open_wifi(&mut self) {
        self.wifi = Some(WifiPage {
            scanning: true,
            ..Default::default()
        });
        self.send_wifi(Cmd::Scan);
        self.dirty = true;
    }

    fn send_wifi(&mut self, cmd: Cmd) {
        if self.wifi_tx.is_none() {
            let Some(wake) = self.wake.clone() else {
                return;
            };
            self.wifi_tx = Some(wifi::spawn(self.wifi_ch.0.clone(), move || wake()));
        }
        if let Some(tx) = &self.wifi_tx {
            let _ = tx.send(cmd);
        }
    }

    pub(super) fn poll_wifi(&mut self) {
        let mut rescan = false;
        while let Ok(msg) = self.wifi_ch.1.try_recv() {
            let Some(w) = self.wifi.as_mut() else {
                continue;
            };
            match msg {
                Msg::Networks { list, done } => {
                    w.scanning = !done;
                    match list {
                        Ok(l) => {
                            w.error = None;
                            w.set_list(l);
                        }
                        Err(e) => w.error = Some(e),
                    }
                }
                Msg::Connected { ssid, ok } => {
                    w.joining = None;
                    w.failed = !ok;
                    if ok {
                        rescan = true;
                        w.scanning = true;
                    } else if let Some(n) = w.list.iter().find(|n| n.ssid == ssid) {
                        // Ask for the password again (a saved one may be out of date).
                        if !matches!(n.security, Security::Open | Security::Other) {
                            w.keyboard = Some((ssid, n.security, Keyboard::default()));
                        }
                    }
                }
            }
            self.dirty = true;
        }
        if rescan {
            self.send_wifi(Cmd::Scan);
        }
    }

    /// Typing a password: letters from a physical keyboard go to it.
    pub fn typing(&self) -> bool {
        self.wifi.as_ref().is_some_and(|w| w.keyboard.is_some())
    }

    pub fn type_text(&mut self, text: &str) {
        if let Some((_, _, k)) = self.wifi.as_mut().and_then(|w| w.keyboard.as_mut()) {
            k.type_str(text);
            self.dirty = true;
        }
    }

    /// X on the controller, Backspace on a keyboard.
    pub fn type_delete(&mut self) {
        if let Some((_, _, k)) = self.wifi.as_mut().and_then(|w| w.keyboard.as_mut()) {
            k.delete();
            self.dirty = true;
        }
    }

    /// Start on the controller, Enter on a keyboard: join with what was typed.
    pub fn type_done(&mut self) {
        let Some(w) = self.wifi.as_mut() else { return };
        if !matches!(&w.keyboard, Some((_, _, k)) if k.text.chars().count() >= MIN_LEN) {
            return;
        }
        if let Some((ssid, security, k)) = w.keyboard.take() {
            w.joining = Some(ssid.clone());
            w.failed = false;
            self.send_wifi(Cmd::Connect {
                ssid,
                security,
                password: Some(k.text),
            });
            self.dirty = true;
        }
    }

    pub(super) fn wifi_step(&mut self, d: Dir) {
        let Some(w) = self.wifi.as_mut() else { return };
        if let Some((_, _, k)) = w.keyboard.as_mut() {
            k.step(d);
        } else {
            match d {
                Dir::Up => w.sel = w.sel.saturating_sub(1),
                Dir::Down => w.sel = (w.sel + 1).min(w.list.len().saturating_sub(1)),
                Dir::Left => self.wifi = None,
                Dir::Right => {}
            }
        }
        self.dirty = true;
    }

    pub(super) fn wifi_back(&mut self) {
        let Some(w) = self.wifi.as_mut() else { return };
        if w.keyboard.take().is_none() {
            self.wifi = None;
        }
        self.dirty = true;
    }

    /// Y: shift while typing, otherwise scan again.
    pub(super) fn wifi_refresh(&mut self) {
        let Some(w) = self.wifi.as_mut() else { return };
        self.dirty = true;
        if let Some((_, _, k)) = w.keyboard.as_mut() {
            k.shift = !k.shift;
        } else if !w.scanning {
            w.scanning = true;
            self.send_wifi(Cmd::Scan);
        }
    }

    pub(super) fn wifi_confirm(&mut self) {
        let Some(w) = self.wifi.as_mut() else { return };
        self.dirty = true;
        if let Some((_, _, k)) = w.keyboard.as_mut() {
            if k.press() {
                self.type_done();
            }
            return;
        }
        let Some(n) = w.list.get(w.sel) else { return };
        if w.joining.is_some() || n.connected {
            return;
        }
        w.failed = false;
        match n.security {
            Security::Other => w.failed = true,
            security if security == Security::Open || n.saved => {
                let ssid = n.ssid.clone();
                w.joining = Some(ssid.clone());
                self.send_wifi(Cmd::Connect {
                    ssid,
                    security,
                    password: None,
                });
            }
            security => w.keyboard = Some((n.ssid.clone(), security, Keyboard::default())),
        }
    }

    /// Pointer over entry `i`: a network, or a key counted row by row.
    pub(super) fn wifi_hover(&mut self, i: usize) {
        let Some(w) = self.wifi.as_mut() else { return };
        if let Some((_, _, k)) = w.keyboard.as_mut() {
            let mut left = i;
            for (r, row) in k.rows().iter().enumerate() {
                if left < row.len() {
                    self.dirty |= k.at != (r, left);
                    k.at = (r, left);
                    return;
                }
                left -= row.len();
            }
        } else if i < w.list.len() && w.sel != i {
            w.sel = i;
            self.dirty = true;
        }
    }

    /// For `--screenshot --panel wifi|keyboard`: sample networks.
    pub fn test_open_wifi(&mut self, keyboard: bool) {
        let net = |ssid: &str, bars, saved, connected| Network {
            ssid: ssid.into(),
            bars,
            security: Security::Wpa2,
            saved,
            connected,
        };
        self.wifi = Some(WifiPage {
            list: vec![
                net("Casa 5G", 3, true, true),
                net("Casa", 3, true, false),
                net("Vecino_2.4G", 2, false, false),
                net("Cafetería", 1, false, false),
            ],
            sel: 2,
            keyboard: keyboard.then(|| {
                let mut k = Keyboard {
                    at: (1, 2),
                    ..Default::default()
                };
                k.type_str("secreto");
                ("Vecino_2.4G".into(), Security::Wpa2, k)
            }),
            ..Default::default()
        });
    }

    /// Draws the page inside the panel that starts at `x0` and is `w` wide.
    pub(super) fn draw_wifi(&mut self, x0: f32, w: f32, sc: f32) {
        // Taken out while drawing, so the drawing calls can borrow the app.
        let Some(page) = self.wifi.take() else { return };
        let pad = 48.0 * sc;
        let (rx, rw) = (x0 + pad - 16.0 * sc, w - 2.0 * pad + 32.0 * sc);
        let title = match &page.keyboard {
            Some((ssid, _, _)) => ssid.clone(),
            None => "Wi-Fi".into(),
        };
        let title = self.fit(&title, 40.0 * sc, w - 2.0 * pad);
        self.draw_text(
            &title,
            40.0 * sc,
            true,
            None,
            x0 + pad,
            56.0 * sc,
            WHITE,
            1.0,
        );
        let s = self.s;
        let note = if page.joining.is_some() {
            Some(s.connecting)
        } else if page.failed {
            Some(s.connect_failed)
        } else if page.keyboard.is_some() {
            Some(s.password)
        } else if page.error == Some(Error::Location) {
            Some(s.need_location)
        } else if page.error.is_some() {
            Some(s.wifi_unavailable)
        } else if page.scanning {
            Some(s.searching)
        } else if page.list.is_empty() {
            Some(s.no_networks)
        } else {
            None
        };
        if let Some(note) = note {
            self.draw_text(
                note,
                22.0 * sc,
                false,
                Some(w - 2.0 * pad),
                x0 + pad,
                116.0 * sc,
                SOFT,
                1.0,
            );
        }
        match &page.keyboard {
            Some((_, _, k)) => self.draw_keyboard(k, rx, rw, sc),
            None => self.draw_networks(&page, rx, rw, sc),
        }
        self.wifi = Some(page);
    }

    fn draw_networks(&mut self, page: &WifiPage, rx: f32, rw: f32, sc: f32) {
        let s = self.s;
        let (rh, mut y) = (72.0 * sc, 180.0 * sc);
        let first = page.sel.saturating_sub(VISIBLE - 1);
        for (i, n) in page.list.iter().enumerate().skip(first).take(VISIBLE) {
            let on = i == page.sel && !self.mouse_away;
            if on {
                self.highlight(rx, y, rw, rh, sc);
            }
            let ic = 34.0 * sc;
            let icon = &mut self.icons.wifi[n.bars.min(3) as usize];
            blit(
                &mut self.canvas,
                icon,
                rx + 20.0 * sc,
                y + (rh - ic) / 2.0,
                ic,
                ic,
                1.0,
                WHITE,
            );
            let kind = if n.connected {
                s.connected
            } else if n.saved {
                s.saved
            } else if n.security == Security::Open {
                s.open_network
            } else {
                s.secured
            };
            let (kw, kh) = self.text_size(kind, 22.0 * sc, false);
            let name = self.fit(&n.ssid, 28.0 * sc, rw - kw - 120.0 * sc);
            let (_, th) = self.text_size(&name, 28.0 * sc, on);
            self.draw_text(
                &name,
                28.0 * sc,
                on,
                None,
                rx + 70.0 * sc,
                y + (rh - th) / 2.0,
                WHITE,
                1.0,
            );
            self.draw_text(
                kind,
                22.0 * sc,
                false,
                None,
                rx + rw - 20.0 * sc - kw,
                y + (rh - kh) / 2.0,
                if on { WHITE } else { SOFT },
                1.0,
            );
            self.hits.push((Hit::PanelRow(i), (rx, y, rw, rh)));
            y += rh + 6.0 * sc;
        }
    }

    fn draw_keyboard(&mut self, k: &Keyboard, rx: f32, rw: f32, sc: f32) {
        let s = self.s;
        // What was typed, hidden unless asked.
        let shown = if k.show {
            k.text.clone()
        } else {
            "•".repeat(k.text.chars().count())
        };
        let (bx, by, bh) = (rx, 170.0 * sc, 76.0 * sc);
        fill(&mut self.canvas, bx, by, rw, bh, (36, 40, 54), 1.0);
        if !shown.is_empty() {
            // The end is what matters while typing.
            let mut tail = shown.clone();
            while self.text_size(&tail, 30.0 * sc, false).0 > rw - 40.0 * sc {
                tail.remove(0);
            }
            let (_, th) = self.text_size(&tail, 30.0 * sc, false);
            self.draw_text(
                &tail,
                30.0 * sc,
                false,
                None,
                bx + 20.0 * sc,
                by + (bh - th) / 2.0,
                WHITE,
                1.0,
            );
        }
        let (gap, kh) = (6.0 * sc, 72.0 * sc);
        let mut y = by + bh + 24.0 * sc;
        let mut index = 0;
        for (r, row) in k.rows().into_iter().enumerate() {
            let kw = (rw - gap * (row.len() - 1) as f32) / row.len() as f32;
            for (c, key) in row.into_iter().enumerate() {
                let x = rx + c as f32 * (kw + gap);
                let on = k.at == (r, c) && !self.mouse_away;
                let lit = on
                    || (key == Key::Shift && k.shift)
                    || (key == Key::Symbols && k.symbols)
                    || (key == Key::Show && k.show);
                let rk = self.shape(format!("key:{kw:.0}x{kh:.0}"), || {
                    gfx::round_rect(kw as u32, kh as u32, 10.0 * sc)
                });
                let col = if on {
                    self.settings.accent
                } else if lit {
                    (78, 86, 110)
                } else {
                    (44, 50, 68)
                };
                self.draw_shape(&rk, x, y, kw, kh, 1.0, col);
                let label = match key {
                    Key::Char(ch) => ch.to_string(),
                    Key::Shift => "Aa".into(),
                    Key::Symbols => "#+=".into(),
                    Key::Space => "␣".into(),
                    Key::Delete => "←".into(),
                    Key::Show => "•••".into(),
                    Key::Done => s.ok.into(),
                };
                let px = 28.0 * sc;
                let (tw, th) = self.text_size(&label, px, false);
                self.draw_text(
                    &label,
                    px,
                    false,
                    None,
                    x + (kw - tw) / 2.0,
                    y + (kh - th) / 2.0,
                    WHITE,
                    1.0,
                );
                self.hits.push((Hit::PanelRow(index), (x, y, kw, kh)));
                index += 1;
            }
            y += kh + gap;
        }
        let hint = s.keyboard_hint;
        self.draw_text(
            hint,
            20.0 * sc,
            false,
            Some(rw),
            rx,
            y + 14.0 * sc,
            SOFT,
            1.0,
        );
    }
}

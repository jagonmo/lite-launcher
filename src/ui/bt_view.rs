//! The Bluetooth page of the quick panel: paired and nearby devices.

use super::*;
use crate::bt::{self, Cmd, Device, Msg};

/// Devices visible at once.
const VISIBLE: usize = 10;

#[derive(Default)]
pub(super) struct BtPage {
    list: Vec<Device>,
    pub(super) sel: usize,
    scanning: bool,
    unavailable: bool,
    /// Pairing or forgetting is in progress.
    busy: bool,
    failed: bool,
    pin: Option<String>,
    /// Forgetting a device asks for a second press.
    armed: bool,
}

impl BtPage {
    fn set_list(&mut self, list: Vec<Device>) {
        // Keep the same device selected when the order changes.
        let id = self.list.get(self.sel).map(|d| d.id.clone());
        self.list = list;
        self.sel = id
            .and_then(|id| self.list.iter().position(|d| d.id == id))
            .unwrap_or(0);
    }
}

impl App {
    pub(super) fn open_bt(&mut self) {
        self.bt = Some(BtPage {
            scanning: true,
            ..Default::default()
        });
        self.send_bt(Cmd::Scan);
        self.dirty = true;
    }

    fn send_bt(&mut self, cmd: Cmd) {
        if self.bt_tx.is_none() {
            let Some(wake) = self.wake.clone() else {
                return;
            };
            self.bt_tx = Some(bt::spawn(self.bt_ch.0.clone(), move || wake()));
        }
        if let Some(tx) = &self.bt_tx {
            let _ = tx.send(cmd);
        }
    }

    pub(super) fn poll_bt(&mut self) {
        let mut rescan = false;
        while let Ok(msg) = self.bt_ch.1.try_recv() {
            let Some(page) = self.bt.as_mut() else {
                continue;
            };
            match msg {
                Msg::Devices { list, done } => {
                    page.scanning = !done;
                    page.unavailable = list.is_none();
                    if let Some(l) = list {
                        page.set_list(l);
                    }
                }
                Msg::Pin(pin) => page.pin = Some(pin),
                Msg::Done { ok } => {
                    page.busy = false;
                    page.pin = None;
                    page.failed = !ok;
                    page.scanning = true;
                    rescan = true;
                }
            }
            self.dirty = true;
        }
        if rescan {
            self.send_bt(Cmd::Scan);
        }
    }

    pub(super) fn bt_step(&mut self, d: Dir) {
        let Some(page) = self.bt.as_mut() else { return };
        match d {
            Dir::Up => page.sel = page.sel.saturating_sub(1),
            Dir::Down => page.sel = (page.sel + 1).min(page.list.len().saturating_sub(1)),
            Dir::Left => self.bt = None,
            Dir::Right => {}
        }
        if let Some(page) = self.bt.as_mut() {
            page.armed = false;
        }
        self.dirty = true;
    }

    pub(super) fn bt_back(&mut self) {
        self.bt = None;
        self.dirty = true;
    }

    /// Y: search again.
    pub(super) fn bt_refresh(&mut self) {
        let Some(page) = self.bt.as_mut() else { return };
        if !page.scanning && !page.busy {
            page.scanning = true;
            page.failed = false;
            self.dirty = true;
            self.send_bt(Cmd::Scan);
        }
    }

    pub(super) fn bt_confirm(&mut self) {
        let Some(page) = self.bt.as_mut() else { return };
        let Some(d) = page.list.get(page.sel) else {
            return;
        };
        // The worker answers one thing at a time: wait for the search to end.
        if page.busy || page.scanning {
            return;
        }
        let (id, paired) = (d.id.clone(), d.paired);
        self.dirty = true;
        page.failed = false;
        if paired && !page.armed {
            page.armed = true;
            return;
        }
        page.armed = false;
        page.busy = true;
        self.send_bt(if paired {
            Cmd::Forget(id)
        } else {
            Cmd::Pair(id)
        });
    }

    pub(super) fn bt_hover(&mut self, i: usize) {
        let Some(page) = self.bt.as_mut() else { return };
        if i < page.list.len() && page.sel != i {
            page.sel = i;
            page.armed = false;
            self.dirty = true;
        }
    }

    /// For `--screenshot --panel bt`: sample devices.
    pub fn test_open_bt(&mut self) {
        let d = |name: &str, paired| Device {
            id: name.into(),
            name: name.into(),
            paired,
        };
        self.bt = Some(BtPage {
            list: vec![
                d("Wireless Controller", true),
                d("Buds Pro", false),
                d("MX Master 3S", false),
                d("Keychron K2", false),
            ],
            sel: 1,
            ..Default::default()
        });
    }

    /// Draws the page inside the panel that starts at `x0` and is `w` wide.
    pub(super) fn draw_bt(&mut self, x0: f32, w: f32, sc: f32) {
        // Taken out while drawing, so the drawing calls can borrow the app.
        let Some(page) = self.bt.take() else { return };
        let pad = 48.0 * sc;
        let (rx, rw) = (x0 + pad - 16.0 * sc, w - 2.0 * pad + 32.0 * sc);
        self.draw_text(
            "Bluetooth",
            40.0 * sc,
            true,
            None,
            x0 + pad,
            56.0 * sc,
            WHITE,
            1.0,
        );
        let s = self.s;
        let note = if let Some(pin) = &page.pin {
            Some(i18n::fill(s.bt_pin, pin))
        } else {
            let text = if page.busy {
                Some(s.connecting)
            } else if page.armed {
                Some(s.bt_forget)
            } else if page.failed {
                Some(s.bt_failed)
            } else if page.unavailable {
                Some(s.bt_unavailable)
            } else if page.scanning {
                Some(s.searching)
            } else if page.list.is_empty() {
                Some(s.bt_none)
            } else {
                None
            };
            text.map(str::to_string)
        };
        if let Some(note) = note {
            self.draw_text(
                &note,
                22.0 * sc,
                false,
                Some(w - 2.0 * pad),
                x0 + pad,
                116.0 * sc,
                SOFT,
                1.0,
            );
        }
        let (rh, mut y) = (72.0 * sc, 180.0 * sc);
        let first = page.sel.saturating_sub(VISIBLE - 1);
        for (i, d) in page.list.iter().enumerate().skip(first).take(VISIBLE) {
            let on = i == page.sel && !self.mouse_away;
            if on {
                self.highlight(rx, y, rw, rh, sc);
            }
            let kind = if d.paired {
                s.bt_paired
            } else {
                s.bt_available
            };
            let (kw, kh) = self.text_size(kind, 22.0 * sc, false);
            let name = self.fit(&d.name, 28.0 * sc, rw - kw - 72.0 * sc);
            let (_, th) = self.text_size(&name, 28.0 * sc, on);
            self.draw_text(
                &name,
                28.0 * sc,
                on,
                None,
                rx + 24.0 * sc,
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
        self.bt = Some(page);
    }
}

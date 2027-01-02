//! The volume level shown for a moment when the volume buttons are pressed without the
//! panel open. In front of the launcher it is drawn with the rest; over a game it is a small
//! window of its own process, like the panel, which ends when it has nothing to show.

use std::io::{BufRead, Write};
use std::process::{Command, Stdio};

use super::overlay::os;
use super::*;

/// The flag that starts LiteGame as just this indicator, followed by volume and mute (0/1).
pub const FLAG: &str = "--volume-popup";

/// How long it stays after the last press.
const SHOWN: Duration = Duration::from_millis(1600);
/// Size and distance to the bottom of the screen, at 1920×1080.
const SIZE: (f32, f32, f32) = (620.0, 96.0, 90.0);

/// Levels read from the launcher, in the indicator process.
pub(super) type Channel = (
    std::sync::mpsc::Sender<(u8, bool)>,
    std::sync::mpsc::Receiver<(u8, bool)>,
);

pub(super) struct Popup {
    volume: u8,
    muted: bool,
    until: Instant,
}

impl Popup {
    fn new(volume: u8, muted: bool) -> Self {
        Popup {
            volume: volume.min(100),
            muted,
            until: Instant::now() + SHOWN,
        }
    }
}

/// A line sent to the indicator process: "<volume> <muted as 0 or 1>".
fn parse(line: &str) -> Option<(u8, bool)> {
    let (volume, muted) = line.trim().split_once(' ')?;
    Some((volume.parse().ok()?, muted == "1"))
}

/// Place, size and scale of the indicator window on a screen of `sw` × `sh` pixels.
pub fn window_rect(sw: u32, sh: u32) -> (i32, i32, u32, u32, f32) {
    let sc = Lay::new(sw as f32, sh as f32, false).sc;
    let (w, h) = ((SIZE.0 * sc).round() as u32, (SIZE.1 * sc).round() as u32);
    let y = sh.saturating_sub(h + (SIZE.2 * sc).round() as u32);
    ((sw.saturating_sub(w) / 2) as i32, y as i32, w, h, sc)
}

impl App {
    /// A volume button changed the level.
    pub(super) fn show_volume(&mut self, volume: u8, muted: bool) {
        // An open panel already shows it. The panel's process is always there: what counts is
        // whether it is on screen.
        if self.panel.is_some() || self.panel_floating() {
            return;
        }
        if os::in_front().unwrap_or(self.focused) {
            self.volume_popup = Some(Popup::new(volume, muted));
            self.dirty = true;
            return;
        }
        let line = format!("{volume} {}", u8::from(muted));
        if let Some(child) = self.volume_child.as_mut() {
            let running = matches!(child.try_wait(), Ok(None));
            let sent = running
                && child
                    .stdin
                    .as_mut()
                    .is_some_and(|i| writeln!(i, "{line}").is_ok());
            if sent {
                return;
            }
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        self.volume_child = Command::new(exe)
            .arg(FLAG)
            .args(line.split(' '))
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| crate::buttons::note(&format!("volume popup: {e}")))
            .ok();
    }

    /// Turns this process into the indicator: it follows what the launcher writes to it.
    pub fn start_volume_popup(&mut self, sc: f32, volume: u8, muted: bool) {
        self.popup_only = Some(sc);
        self.boot_done = true;
        self.volume_popup = Some(Popup::new(volume, muted));
        let (tx, wake) = (self.popup_ch.0.clone(), self.wake.clone());
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if let Some(level) = parse(&line) {
                    let _ = tx.send(level);
                    if let Some(w) = &wake {
                        w();
                    }
                }
            }
            // The launcher is gone.
            std::process::exit(0);
        });
    }

    /// Once the window is shown: keep it above everything, without the focus.
    pub fn float_volume_popup(&mut self) {
        let (w, h) = self.canvas.window().size();
        os::round_corners(w, h, h / 2);
        os::float_above();
    }

    pub(super) fn poll_volume(&mut self) {
        while let Ok((volume, muted)) = self.popup_ch.1.try_recv() {
            self.volume_popup = Some(Popup::new(volume, muted));
            os::raise();
            self.dirty = true;
        }
        if self
            .volume_popup
            .as_ref()
            .is_some_and(|p| p.until <= Instant::now())
        {
            self.volume_popup = None;
            self.dirty = true;
        }
    }

    pub(super) fn volume_wake(&self) -> Option<Instant> {
        self.volume_popup.as_ref().map(|p| p.until)
    }

    pub(super) fn draw_volume(&mut self, l: &Lay) {
        let Some(p) = self.volume_popup.as_ref() else {
            return;
        };
        let (volume, muted) = (p.volume, p.muted);
        let sc = self.popup_only.unwrap_or(l.sc);
        let (w, h) = ((SIZE.0 * sc).round(), (SIZE.1 * sc).round());
        let (x, y) = match self.popup_only {
            Some(_) => (0.0, 0.0),
            None => (((l.w - w) / 2.0).round(), l.h - h - SIZE.2 * sc),
        };
        let pill = self.shape(format!("pill:{w:.0}x{h:.0}"), || {
            gfx::round_rect(w as u32, h as u32, h / 2.0)
        });
        self.draw_shape(&pill, x, y, w, h, 0.97, (18, 20, 28));

        let label = if muted { self.s.muted } else { self.s.volume };
        let (_, th) = self.text_size(label, 28.0 * sc, true);
        let ty = y + (h - th) / 2.0;
        self.draw_text(label, 28.0 * sc, true, None, x + 40.0 * sc, ty, WHITE, 1.0);
        let value = format!("{volume}%");
        let (vw, _) = self.text_size(&value, 28.0 * sc, true);
        let vx = x + w - 40.0 * sc - vw;
        self.draw_text(&value, 28.0 * sc, true, None, vx, ty, WHITE, 1.0);

        let (bx, bw, bh) = (x + 210.0 * sc, w - 340.0 * sc, 12.0 * sc);
        let by = y + (h - bh) / 2.0;
        fill(&mut self.canvas, bx, by, bw, bh, (60, 66, 84), 1.0);
        if !muted {
            let filled = bw * f32::from(volume) / 100.0;
            let acc = self.settings.accent;
            fill(&mut self.canvas, bx, by, filled, bh, acc, 1.0);
        }
    }

    /// For `--screenshot --show-volume`.
    pub fn test_show_volume(&mut self) {
        self.volume_popup = Some(Popup::new(65, false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_lines() {
        assert_eq!(parse("40 0"), Some((40, false)));
        assert_eq!(parse("0 1\r"), Some((0, true)));
        assert_eq!(parse("loud"), None);
    }

    #[test]
    fn popup_sits_at_the_bottom_center() {
        assert_eq!(window_rect(1920, 1080), (650, 894, 620, 96, 1.0));
    }
}

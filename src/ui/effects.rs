//! Navigation sounds: a tick when the selection moves and another when a value
//! changes. The audio device is closed again shortly after, to stay idle.

use std::time::{Duration, Instant};

use super::App;
use crate::sound;

/// How long the audio device stays open after the last tick.
const KEEP_OPEN: Duration = Duration::from_secs(3);

/// What the user can see selected (first part) and the values they can change.
pub(super) type Snapshot = (String, String);

impl App {
    pub(super) fn snapshot(&self) -> Snapshot {
        let panel = self.panel.as_ref().map(|p| (p.tab, p.sel, p.power));
        let cursor = format!(
            "{:?}",
            (
                self.screen,
                self.focus,
                self.set_sec,
                self.set_item,
                panel,
                self.wifi.as_ref().map(|w| w.sel),
                self.bt.as_ref().map(|b| b.sel),
                self.menu.as_ref().map(|m| m.sel),
                self.browser.as_ref().map(|b| (&b.dir, b.sel)),
            )
        );
        let c = &self.controls;
        let order: Option<Vec<&usize>> = self
            .arranging
            .is_some()
            .then(|| self.rows.iter().flat_map(|r| &r.1).collect());
        let values = format!(
            "{:?}",
            (&self.settings, c.volume, c.brightness, c.output, order)
        );
        (cursor, values)
    }

    /// Ticks if something changed since `before`.
    pub(super) fn feedback(&mut self, before: Snapshot) {
        let now = self.snapshot();
        if now.1 != before.1 {
            self.play_tick(1150.0);
        } else if now.0 != before.0 {
            self.play_tick(720.0);
        }
    }

    fn play_tick(&mut self, freq: f32) {
        if !self.settings.nav_sounds {
            return;
        }
        let wav = sound::tick(freq, 30, 0.16);
        if self.sfx.is_none() {
            let Some(audio) = &self.audio else { return };
            self.sfx = sound::play(audio, &wav);
        } else if let Some(q) = &self.sfx {
            // A held direction must not pile ticks up.
            q.clear();
            let _ = q.queue_audio(&wav.samples);
        }
        self.sfx_until = Instant::now() + KEEP_OPEN;
    }

    pub(super) fn close_idle_audio(&mut self) {
        if self.sfx.is_some() && (!self.focused || Instant::now() >= self.sfx_until) {
            self.sfx = None;
        }
    }

    pub(super) fn audio_wake(&self) -> Option<Instant> {
        self.sfx.as_ref().map(|_| self.sfx_until)
    }
}

//! Touch screen: a tap works like a click and dragging scrolls.

use std::time::Instant;

use super::{App, Dir, Lay, Screen};

/// Movement (in layout pixels at 1080p) before a touch stops being a tap.
const SLOP: f32 = 24.0;
/// Finger travel that moves one entry in Settings and the file browser.
const STEP: f32 = 80.0;
/// Seconds of the release speed added to the scroll, so a flick keeps going.
const FLING: f32 = 0.25;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    /// Still within the slop: a tap if lifted now.
    None,
    Row(usize),
    Page,
    /// Settings and the file browser move the selection instead of scrolling.
    Steps,
    /// Moved over something that does not scroll.
    Ignore,
}

pub(super) struct Touch {
    start: (f32, f32),
    last: (f32, f32),
    at: Instant,
    /// Smoothed finger speed in pixels per second.
    speed: (f32, f32),
    /// Travel not yet turned into a step.
    rest: f32,
    drag: Drag,
}

/// Furthest a row of `n` covers can scroll.
fn row_max(l: &Lay, n: usize) -> f32 {
    let width = n as f32 * (l.cw + l.cgap) - l.cgap;
    (width - (l.w - 2.0 * l.m)).max(0.0)
}

/// Furthest the page can scroll with `nrows` rows.
fn page_max(l: &Lay, nrows: usize) -> f32 {
    if nrows == 0 {
        return 0.0;
    }
    let bottom = l.cover_y(nrows - 1) + l.ch + 50.0 * l.sc;
    (bottom - (l.h - 90.0 * l.sc)).max(0.0)
}

/// Whole steps in `travel` and what is left over.
fn steps(travel: f32, step: f32) -> (i32, f32) {
    let n = (travel / step).trunc();
    (n as i32, travel - n * step)
}

impl App {
    pub fn touch_down(&mut self, wx: i32, wy: i32) {
        let p = self.to_px(wx, wy);
        self.touch = Some(Touch {
            start: p,
            last: p,
            at: Instant::now(),
            speed: (0.0, 0.0),
            rest: 0.0,
            drag: Drag::None,
        });
    }

    pub fn touch_move(&mut self, wx: i32, wy: i32) {
        let p = self.to_px(wx, wy);
        let l = self.lay();
        let Some(mut t) = self.touch.take() else {
            return;
        };
        let (mut dx, mut dy) = (p.0 - t.last.0, p.1 - t.last.1);
        if t.drag == Drag::None {
            let (tx, ty) = (p.0 - t.start.0, p.1 - t.start.1);
            if tx.abs().max(ty.abs()) >= SLOP * l.sc {
                t.drag = self.drag_kind(&l, t.start, tx.abs() > ty.abs());
                (dx, dy) = (tx, ty); // nothing is lost to the slop
            } else {
                self.touch = Some(t);
                return;
            }
        }
        let now = Instant::now();
        let dt = now.duration_since(t.at).as_secs_f32().max(0.008);
        t.speed = (
            0.5 * t.speed.0 + 0.5 * (p.0 - t.last.0) / dt,
            0.5 * t.speed.1 + 0.5 * (p.1 - t.last.1) / dt,
        );
        (t.last, t.at) = (p, now);
        match t.drag {
            Drag::Row(r) => {
                let x = (self.row_target[r] - dx).clamp(0.0, row_max(&l, self.rows[r].1.len()));
                (self.row_scroll[r], self.row_target[r]) = (x, x);
                self.dirty = true;
            }
            Drag::Page => {
                let y = (self.page_target - dy).clamp(0.0, page_max(&l, self.rows.len()));
                (self.page_scroll, self.page_target) = (y, y);
                self.dirty = true;
            }
            Drag::Steps => {
                let (n, rest) = steps(t.rest - dy, STEP * l.sc);
                t.rest = rest;
                for _ in 0..n.abs() {
                    self.step(if n > 0 { Dir::Down } else { Dir::Up });
                }
            }
            Drag::None | Drag::Ignore => {}
        }
        self.touch = Some(t);
    }

    pub fn touch_up(&mut self, wx: i32, wy: i32) {
        let Some(t) = self.touch.take() else {
            return;
        };
        if t.drag == Drag::None {
            self.hover(wx, wy);
            self.click(wx, wy);
            return;
        }
        // A finger that rested before lifting does not fling.
        if t.at.elapsed().as_millis() > 80 {
            return;
        }
        let l = self.lay();
        match t.drag {
            Drag::Row(r) if r < self.rows.len() => {
                self.row_target[r] = (self.row_target[r] - t.speed.0 * FLING)
                    .clamp(0.0, row_max(&l, self.rows[r].1.len()));
            }
            Drag::Page => {
                self.page_target = (self.page_target - t.speed.1 * FLING)
                    .clamp(0.0, page_max(&l, self.rows.len()));
            }
            _ => return,
        }
        self.dirty = true;
    }

    pub fn touch_cancel(&mut self) {
        self.touch = None;
    }

    /// What a drag that started at `at` moves.
    fn drag_kind(&self, l: &Lay, at: (f32, f32), sideways: bool) -> Drag {
        if self.panel.is_some() {
            return if sideways { Drag::Ignore } else { Drag::Steps };
        }
        if self.menu.is_some() || self.arranging.is_some() {
            return Drag::Ignore;
        }
        if self.screen != Screen::Home {
            return if sideways { Drag::Ignore } else { Drag::Steps };
        }
        if !sideways {
            return Drag::Page;
        }
        let y = at.1 + self.page_scroll;
        (0..self.rows.len())
            .find(|&r| y >= l.row_label_y(r) && y <= l.cover_y(r) + l.ch)
            .map_or(Drag::Ignore, Drag::Row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_limits() {
        let l = Lay::new(1920.0, 1080.0, true);
        assert_eq!(row_max(&l, 2), 0.0);
        let far = row_max(&l, 20);
        // The last cover ends at the right margin.
        assert!((l.cover_x(19, far) + l.cw - (l.w - l.m)).abs() < 0.5);
        assert_eq!(page_max(&l, 0), 0.0);
        assert!(page_max(&l, 3) > page_max(&l, 2));
    }

    #[test]
    fn drag_steps() {
        assert_eq!(steps(50.0, 80.0), (0, 50.0));
        assert_eq!(steps(170.0, 80.0), (2, 10.0));
        assert_eq!(steps(-90.0, 80.0), (-1, -10.0));
    }
}

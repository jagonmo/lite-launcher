//! A simple, controller-friendly file browser to add a game or app (an .exe, a shortcut, a
//! script, Moonlight…) to `games.json` without typing a path.

use super::*;
use std::path::{Path, PathBuf};

const ROW_H: f32 = 64.0;
/// Folders with more entries than this are cut (huge system folders would just be noise).
const MAX_ENTRIES: usize = 3000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EntryKind {
    /// A starting place (Desktop, Start menu, Program Files, a drive…).
    Place,
    /// Go up one folder (or back to the starting places).
    Up,
    Dir,
    /// Something that can be launched.
    File,
}

#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub label: String,
    pub path: PathBuf,
    pub kind: EntryKind,
}

/// Whether a file can be used as a cover.
fn is_image(name: &str) -> bool {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    ext.is_some_and(|e| matches!(e.as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp"))
}

pub struct Browser {
    /// Set when picking the cover of this game, not adding one.
    cover_for: Option<String>,
    /// Folder being shown (`None` = the starting places).
    pub(super) dir: Option<PathBuf>,
    entries: Vec<Entry>,
    pub(super) sel: usize,
    top: usize,
    opened: Instant,
    /// Listing in progress on a thread (slow drives must not freeze the UI).
    loading: Option<std::sync::mpsc::Receiver<(Option<PathBuf>, Vec<Entry>)>>,
}

/// Whether a file can be added as a game or app.
pub(super) fn is_launchable(name: &str, executable: bool) -> bool {
    let lower = name.to_ascii_lowercase();
    let ext = Path::new(&lower)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    if cfg!(windows) {
        matches!(ext, "exe" | "lnk" | "url" | "bat" | "cmd" | "gfnpc")
    } else {
        matches!(ext, "appimage" | "sh" | "x86_64" | "x86")
            || (executable && !lower.starts_with('.'))
    }
}

/// Folders first, then files, each alphabetically (case-insensitive).
pub(super) fn sort_entries(v: &mut [Entry]) {
    v.sort_by(|a, b| {
        let rank = |k: EntryKind| match k {
            EntryKind::Up => 0,
            EntryKind::Place => 1,
            EntryKind::Dir => 2,
            EntryKind::File => 3,
        };
        rank(a.kind)
            .cmp(&rank(b.kind))
            .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
    });
}

/// Where browsing starts: the usual places games and apps live, plus every drive.
fn places() -> Vec<Entry> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut v: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        if let Some(h) = env("USERPROFILE") {
            v.push(h.join("Desktop"));
            v.push(h.join(r"OneDrive\Desktop"));
            v.push(h.join("Downloads"));
            v.push(h.join("Pictures"));
        }
        if let Some(a) = env("APPDATA") {
            v.push(a.join(r"Microsoft\Windows\Start Menu\Programs"));
        }
        if let Some(p) = env("ProgramData") {
            v.push(p.join(r"Microsoft\Windows\Start Menu\Programs"));
        }
        for k in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(p) = env(k) {
                v.push(p);
            }
        }
        v.extend((b'A'..=b'Z').map(|d| PathBuf::from(format!("{}:\\", d as char))));
    } else {
        if let Some(h) = env("HOME") {
            v.push(h.join("Desktop"));
            v.push(h.join("Downloads"));
            v.push(h.join("Applications"));
            v.push(h.clone());
        }
        v.push(PathBuf::from("/opt"));
        v.push(PathBuf::from("/"));
    }
    let mut seen = std::collections::HashSet::new();
    v.into_iter()
        .filter(|p| p.is_dir() && seen.insert(p.clone()))
        .map(|p| Entry {
            label: p.display().to_string(),
            path: p,
            kind: EntryKind::Place,
        })
        .collect()
}

#[cfg(unix)]
fn is_executable(md: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    md.is_file() && md.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_md: &std::fs::Metadata) -> bool {
    false
}

/// Folders and launchable files inside `dir` (hidden and system entries skipped).
fn list_dir(dir: &Path, images: bool) -> Vec<Entry> {
    let mut v = vec![Entry {
        label: String::new(),
        path: dir.parent().map(Path::to_path_buf).unwrap_or_default(),
        kind: EntryKind::Up,
    }];
    let Ok(rd) = std::fs::read_dir(dir) else {
        return v;
    };
    for e in rd.flatten().take(MAX_ENTRIES) {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.starts_with('$') {
            continue;
        }
        let Ok(md) = std::fs::metadata(e.path()) else {
            continue;
        };
        let kind = if md.is_dir() {
            EntryKind::Dir
        } else if if images {
            is_image(&name)
        } else {
            is_launchable(&name, is_executable(&md))
        } {
            EntryKind::File
        } else {
            continue;
        };
        v.push(Entry {
            label: name,
            path: e.path(),
            kind,
        });
    }
    sort_entries(&mut v);
    v
}

impl App {
    pub(super) fn open_browser(&mut self) {
        self.browser = Some(Browser {
            cover_for: None,
            dir: None,
            entries: Vec::new(),
            sel: 0,
            top: 0,
            opened: Instant::now(),
            loading: None,
        });
        self.screen = Screen::Browser;
        self.browse_to(None);
        self.dirty = true;
    }

    /// Opens the browser to pick the cover of a game.
    pub(super) fn pick_cover(&mut self, game: usize) {
        let Some(id) = self.games.get(game).map(|g| g.id.clone()) else {
            return;
        };
        self.open_browser();
        if let Some(b) = self.browser.as_mut() {
            b.cover_for = Some(id);
        }
    }

    /// Opens the browser, optionally inside `dir` (for test screenshots).
    pub fn test_browse(&mut self, dir: Option<&str>) {
        self.open_browser();
        if let Some(d) = dir {
            self.browse_to(Some(PathBuf::from(d)));
        }
    }

    fn browse_to(&mut self, dir: Option<PathBuf>) {
        let Some(b) = self.browser.as_mut() else {
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        b.loading = Some(rx);
        // The starting places are listed before `cover_for` is set: they are the same.
        let images = b.cover_for.is_some();
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            let entries = match &dir {
                Some(d) => list_dir(d, images),
                None => places(),
            };
            if tx.send((dir, entries)).is_ok() {
                if let Some(w) = &wake {
                    w();
                }
            }
        });
    }

    /// Applies a finished folder listing.
    pub(super) fn poll_browser(&mut self) {
        let Some(b) = self.browser.as_mut() else {
            return;
        };
        let Some(Ok((dir, entries))) = b.loading.as_ref().map(|rx| rx.try_recv()) else {
            return;
        };
        let from = b.dir.clone();
        b.entries = entries;
        // Going up: keep the folder we came from selected.
        b.sel = from
            .and_then(|f| b.entries.iter().position(|e| e.path == f))
            .unwrap_or(0);
        b.top = 0;
        b.dir = dir;
        b.loading = None;
        self.dirty = true;
    }

    pub(super) fn browser_loading(&self) -> bool {
        self.browser.as_ref().is_some_and(|b| b.loading.is_some())
    }

    pub(super) fn browser_step(&mut self, d: Dir) {
        let Some(b) = self.browser.as_mut() else {
            return;
        };
        let n = b.entries.len();
        if n == 0 {
            return;
        }
        b.sel = match d {
            Dir::Up => b.sel.saturating_sub(1),
            Dir::Down => (b.sel + 1).min(n - 1),
            Dir::Left => b.sel.saturating_sub(8),
            Dir::Right => (b.sel + 8).min(n - 1),
        };
        self.dirty = true;
    }

    pub(super) fn browser_confirm(&mut self) {
        if self.browser_loading() {
            return;
        }
        let Some(b) = self.browser.as_ref() else {
            return;
        };
        let Some(e) = b.entries.get(b.sel).cloned() else {
            return;
        };
        match e.kind {
            EntryKind::Place | EntryKind::Dir => self.browse_to(Some(e.path)),
            EntryKind::Up => {
                let up = b
                    .dir
                    .as_ref()
                    .and_then(|d| d.parent())
                    .map(Path::to_path_buf);
                self.browse_to(up);
            }
            EntryKind::File => match b.cover_for.clone() {
                Some(id) => {
                    self.close_browser();
                    self.choose_cover(id, e.path);
                }
                None => self.add_from_browser(&e.path),
            },
        }
    }

    /// B: up one folder; from the starting places, back to Settings.
    pub(super) fn browser_back(&mut self) {
        let Some(b) = self.browser.as_ref() else {
            return;
        };
        match b.dir.clone() {
            Some(d) => {
                let up = d.parent().map(Path::to_path_buf);
                self.browse_to(up);
            }
            None => self.close_browser(),
        }
    }

    pub(super) fn close_browser(&mut self) {
        let cover = self.browser.take().is_some_and(|b| b.cover_for.is_some());
        self.screen = if cover {
            Screen::Home
        } else {
            Screen::Settings
        };
        self.set_since = Instant::now();
        self.dirty = true;
    }

    pub(super) fn browser_hover(&mut self, i: usize) {
        if let Some(b) = self.browser.as_mut() {
            if b.sel != i && i < b.entries.len() {
                b.sel = i;
                self.dirty = true;
            }
        }
    }

    fn add_from_browser(&mut self, path: &Path) {
        let p = path.to_string_lossy().into_owned();
        match library::custom::add(&crate::platform::config_file(), &p, None) {
            Ok(name) => {
                self.browser = None;
                self.screen = Screen::Home;
                self.rescan_now();
                // Focus the new entry.
                if let Some(f) = self
                    .games
                    .iter()
                    .find(|g| library::custom::entry_path(g) == Some(p.as_str()))
                    .map(|g| g.id.clone())
                    .and_then(|id| self.find_focus(&id))
                {
                    self.focus = Some(f);
                    let l = self.lay();
                    self.follow_focus(&l);
                }
                self.set_status(i18n::fill(self.s.added, &name));
            }
            Err(e) => self.set_status(format!("{}: {e}", i18n::fill(self.s.add_failed, &p))),
        }
        self.dirty = true;
    }

    /// Label for the A button in the footer, by what is selected.
    pub(super) fn browser_confirm_label(&self) -> &'static str {
        let cover = self.browser.as_ref().is_some_and(|b| b.cover_for.is_some());
        match self
            .browser
            .as_ref()
            .and_then(|b| b.entries.get(b.sel))
            .map(|e| e.kind)
        {
            Some(EntryKind::File) if cover => self.s.use_image,
            Some(EntryKind::File) => self.s.add,
            _ => self.s.open,
        }
    }

    pub(super) fn draw_browser(&mut self, l: &Lay) {
        let sc = l.sc;
        let s = self.s;
        let acc = self.settings.accent;
        let Some((dir, opened, top0, sel, n)) = self
            .browser
            .as_ref()
            .map(|b| (b.dir.clone(), b.opened, b.top, b.sel, b.entries.len()))
        else {
            return;
        };
        let p = clamp01(opened.elapsed().as_secs_f32() / 0.18);
        if p < 1.0 {
            self.animating = true;
            self.anim_reason = "browser";
        }
        fill(&mut self.canvas, 0.0, 0.0, l.w, l.h, (14, 16, 22), 0.96 * p);
        let cover = self.browser.as_ref().is_some_and(|b| b.cover_for.is_some());

        let x0 = 96.0 * sc;
        let row_w = l.w - 2.0 * x0;
        self.draw_text(
            if cover {
                s.choose_cover
            } else {
                s.browse_title
            },
            44.0 * sc,
            true,
            None,
            x0,
            40.0 * sc,
            WHITE,
            p,
        );
        let sub = match &dir {
            Some(d) => d.display().to_string(),
            None if cover => s.cover_hint.to_string(),
            None => s.add_hint.to_string(),
        };
        self.draw_text(&sub, 24.0 * sc, false, Some(row_w), x0, 104.0 * sc, DIM, p);

        // Visible window of rows, keeping the selection on screen.
        let y0 = 160.0 * sc;
        let rh = ROW_H * sc;
        let visible = (((l.h - 110.0 * sc) - y0) / rh).floor().max(1.0) as usize;
        let mut top = top0;
        if sel < top {
            top = sel;
        } else if sel >= top + visible {
            top = sel + 1 - visible;
        }
        if let Some(bm) = self.browser.as_mut() {
            bm.top = top;
        }
        let entries: Vec<Entry> = self.browser.as_ref().map_or(Vec::new(), |b| {
            b.entries.iter().skip(top).take(visible).cloned().collect()
        });
        let only_up = n == 1 && entries.first().is_some_and(|e| e.kind == EntryKind::Up);
        for (k, e) in entries.iter().enumerate() {
            let i = top + k;
            let y = y0 + k as f32 * rh;
            let on = i == sel && !self.mouse_away;
            if on {
                let rk = self.shape(format!("rr:{row_w:.0}x{:.0}:browse", rh - 8.0 * sc), || {
                    gfx::round_rect(row_w as u32, (rh - 8.0 * sc) as u32, 12.0 * sc)
                });
                self.draw_shape(&rk, x0, y, row_w, rh - 8.0 * sc, p, acc);
            }
            // Small mark: folder (box) or launchable file (dot).
            let (mx, my) = (x0 + 24.0 * sc, y + (rh - 8.0 * sc) / 2.0);
            match e.kind {
                EntryKind::File => {
                    let d = 14.0 * sc;
                    let dk = self.shape(format!("circle:{d:.0}"), || gfx::circle(d as u32));
                    let col = if on { WHITE } else { acc };
                    self.draw_shape(&dk, mx, my - d / 2.0, d, d, p, col);
                }
                _ => {
                    let (fw, fh) = (26.0 * sc, 20.0 * sc);
                    let fk = self.shape(format!("rr:{fw:.0}x{fh:.0}:folder"), || {
                        gfx::round_rect(fw as u32, fh as u32, 4.0 * sc)
                    });
                    self.draw_shape(
                        &fk,
                        mx - 6.0 * sc,
                        my - fh / 2.0,
                        fw,
                        fh,
                        p,
                        if on { WHITE } else { SOFT },
                    );
                }
            }
            let label = match e.kind {
                EntryKind::Up if b_dir_is_root(&e.path) => s.places.to_string(),
                EntryKind::Up => s.up_folder.to_string(),
                _ => e.label.clone(),
            };
            let (_, th) = self.text_size(&label, 28.0 * sc, false);
            self.draw_text(
                &label,
                28.0 * sc,
                on,
                Some(row_w - 90.0 * sc),
                x0 + 64.0 * sc,
                y + (rh - 8.0 * sc - th) / 2.0,
                WHITE,
                p,
            );
            self.hits
                .push((Hit::BrowserRow(i), (x0, y, row_w, rh - 8.0 * sc)));
        }
        if only_up {
            self.draw_text(
                s.empty_folder,
                26.0 * sc,
                false,
                None,
                x0 + 64.0 * sc,
                y0 + rh + 16.0 * sc,
                DIM,
                p,
            );
        }
    }
}

/// The "up" entry of a drive root points to an empty path: it goes back to the places.
fn b_dir_is_root(up_target: &Path) -> bool {
    up_target.as_os_str().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launchable_files() {
        if cfg!(windows) {
            assert!(is_launchable("Moonlight.exe", false));
            assert!(is_launchable("Juego.LNK", false));
            assert!(!is_launchable("readme.txt", false));
        } else {
            assert!(is_launchable("Cartridges.AppImage", false));
            assert!(is_launchable("start.sh", false));
            assert!(is_launchable("game", true));
            assert!(!is_launchable("notes.txt", false));
            assert!(!is_launchable(".hidden", true));
        }
    }

    #[test]
    fn image_files() {
        assert!(is_image("portada.JPG"));
        assert!(is_image("a.b.webp"));
        assert!(!is_image("juego.exe"));
        assert!(!is_image("png"));
    }

    #[test]
    fn folders_before_files() {
        let e = |l: &str, k| Entry {
            label: l.into(),
            path: PathBuf::new(),
            kind: k,
        };
        let mut v = vec![
            e("zeta.exe", EntryKind::File),
            e("Beta", EntryKind::Dir),
            e("", EntryKind::Up),
            e("alpha", EntryKind::Dir),
            e("Alpha.exe", EntryKind::File),
        ];
        sort_entries(&mut v);
        let labels: Vec<&str> = v.iter().map(|x| x.label.as_str()).collect();
        assert_eq!(labels, ["", "alpha", "Beta", "Alpha.exe", "zeta.exe"]);
    }
}

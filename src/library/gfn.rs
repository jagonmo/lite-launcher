//! GeForce NOW: the per-game shortcuts the GeForce NOW app creates ("Create shortcut"):
//! `.gfnpc` files on the desktop, and shortcuts in the Start menu "NVIDIA Corporation\Games"
//! folder. Each one opens the game in the GeForce NOW app; no account data is read.

use super::{Art, Game, Launch};
use std::path::Path;

/// "GeForce NOW Fortnite.gfnpc" / "Fortnite on GeForce NOW.lnk" → "Fortnite".
#[cfg_attr(not(windows), allow(dead_code))]
pub fn name_from_file(file: &str) -> Option<String> {
    let stem = Path::new(file).file_stem()?.to_string_lossy().into_owned();
    let mut n = stem.trim();
    for p in ["GeForce NOW", "GeForceNOW"] {
        if let Some(rest) = n.strip_prefix(p) {
            n = rest.trim_start_matches([' ', '-', ':', '_']).trim();
        }
    }
    for s in [" on GeForce NOW", " - GeForce NOW", " (GeForce NOW)"] {
        if let Some(rest) = n.strip_suffix(s) {
            n = rest.trim();
        }
    }
    (!n.is_empty()).then(|| n.to_string())
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn game_from(path: &Path) -> Option<Game> {
    let name = name_from_file(&path.file_name()?.to_string_lossy())?;
    Some(Game {
        id: format!("gfn:{}", name.to_lowercase()),
        name,
        platform: "GeForce NOW".into(),
        launch: Launch::Exec {
            program: path.to_string_lossy().into_owned(),
            args: Vec::new(),
            workdir: None,
        },
        art: Art::default(),
        last_played: 0,
    })
}

/// Folders where GeForce NOW leaves its game shortcuts.
#[cfg(windows)]
fn folders() -> Vec<(std::path::PathBuf, &'static [&'static str])> {
    let env = |k: &str| std::env::var_os(k).map(std::path::PathBuf::from);
    let mut v: Vec<(std::path::PathBuf, &'static [&'static str])> = Vec::new();
    for d in [
        env("USERPROFILE").map(|h| h.join("Desktop")),
        env("USERPROFILE").map(|h| h.join(r"OneDrive\Desktop")),
        env("PUBLIC").map(|p| p.join("Desktop")),
    ]
    .into_iter()
    .flatten()
    {
        v.push((d, &["gfnpc"]));
    }
    for base in [env("APPDATA"), env("ProgramData")].into_iter().flatten() {
        v.push((
            base.join(r"Microsoft\Windows\Start Menu\Programs\NVIDIA Corporation\Games"),
            &["lnk", "url", "gfnpc"],
        ));
    }
    v
}

#[cfg(windows)]
pub fn scan() -> Vec<Game> {
    let mut out: Vec<Game> = Vec::new();
    for (dir, exts) in folders() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let ext = p
                .extension()
                .map(|x| x.to_string_lossy().to_ascii_lowercase());
            if !ext.is_some_and(|x| exts.contains(&x.as_str())) {
                continue;
            }
            if let Some(g) = game_from(&p) {
                if !out.iter().any(|o| o.id == g.id) {
                    out.push(g);
                }
            }
        }
    }
    out
}

#[cfg(not(windows))]
pub fn scan() -> Vec<Game> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_names() {
        assert_eq!(
            name_from_file("GeForce NOW Fortnite.gfnpc").as_deref(),
            Some("Fortnite")
        );
        assert_eq!(
            name_from_file("GeForce NOW - Cyberpunk 2077.gfnpc").as_deref(),
            Some("Cyberpunk 2077")
        );
        assert_eq!(
            name_from_file("Fortnite on GeForce NOW.lnk").as_deref(),
            Some("Fortnite")
        );
        assert_eq!(name_from_file("Hades.gfnpc").as_deref(), Some("Hades"));
        assert_eq!(name_from_file("GeForce NOW.gfnpc"), None);
        let g = game_from(Path::new("/d/GeForce NOW Fortnite.gfnpc")).unwrap();
        assert_eq!(g.id, "gfn:fortnite");
        assert_eq!(g.platform, "GeForce NOW");
    }
}

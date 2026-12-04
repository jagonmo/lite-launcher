//! GOG Galaxy: every subkey of `HKLM\SOFTWARE\GOG.com\Games` (32-bit view) is an installed game.
//! GOG games are DRM-free, so they are started directly from their executable.

use super::{Art, Game, Launch};
use std::path::PathBuf;

/// A game from the registry values of one subkey (`None` if it has no name or executable).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn game_from(id: &str, name: &str, exe: &str, workdir: &str) -> Option<Game> {
    let (name, exe) = (name.trim(), exe.trim());
    if name.is_empty() || exe.is_empty() {
        return None;
    }
    Some(Game {
        id: format!("gog:{id}"),
        name: name.to_string(),
        platform: "GOG".into(),
        launch: Launch::Exec {
            program: exe.to_string(),
            args: Vec::new(),
            workdir: Some(workdir.trim())
                .filter(|w| !w.is_empty())
                .map(PathBuf::from),
        },
        art: Art::default(),
        last_played: 0,
    })
}

#[cfg(windows)]
pub fn scan() -> Vec<Game> {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let Ok(games) = hklm
        .open_subkey(r"SOFTWARE\WOW6432Node\GOG.com\Games")
        .or_else(|_| hklm.open_subkey(r"SOFTWARE\GOG.com\Games"))
    else {
        return Vec::new();
    };
    games
        .enum_keys()
        .flatten()
        .filter_map(|id| {
            let k = games.open_subkey(&id).ok()?;
            let v = |n: &str| k.get_value::<String, _>(n).unwrap_or_default();
            let exe = v("exe");
            if !std::path::Path::new(&exe).is_file() {
                return None; // uninstalled leftovers
            }
            let wd = Some(v("workingDir"))
                .filter(|w| !w.is_empty())
                .unwrap_or_else(|| v("path"));
            game_from(&id, &v("gameName"), &exe, &wd)
        })
        .collect()
}

#[cfg(not(windows))]
pub fn scan() -> Vec<Game> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_name_and_exe() {
        let g = game_from(
            "1207658924",
            "Unreal Gold",
            r"C:\GOG Games\Unreal\System\Unreal.exe",
            r"C:\GOG Games\Unreal\System",
        )
        .unwrap();
        assert_eq!(g.id, "gog:1207658924");
        assert_eq!(g.platform, "GOG");
        assert!(game_from("1", "", "x.exe", "").is_none());
        assert!(game_from("1", "Game", " ", "").is_none());
    }
}

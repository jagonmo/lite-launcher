//! Ubisoft Connect: `HKLM\SOFTWARE\Ubisoft\Launcher\Installs\<id>` (32-bit view) with an
//! `InstallDir` value per installed game; launched with `uplay://launch/<id>/0`.

use super::{Art, Game, Launch};

/// `D:/Games/Ubisoft/Far Cry 5/` → "Far Cry 5" (the registry has no display name).
pub fn name_from_dir(dir: &str) -> Option<String> {
    dir.trim()
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .map(str::trim)
        .filter(|n| !n.is_empty() && !n.ends_with(':'))
        .map(str::to_owned)
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn game_from(id: &str, install_dir: &str) -> Option<Game> {
    let id = id.trim();
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(Game {
        id: format!("ubisoft:{id}"),
        name: name_from_dir(install_dir)?,
        platform: "Ubisoft".into(),
        launch: Launch::Uri(format!("uplay://launch/{id}/0")),
        art: Art::default(),
        last_played: 0,
    })
}

#[cfg(windows)]
pub fn scan() -> Vec<Game> {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let Ok(installs) = hklm
        .open_subkey(r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs")
        .or_else(|_| hklm.open_subkey(r"SOFTWARE\Ubisoft\Launcher\Installs"))
    else {
        return Vec::new();
    };
    installs
        .enum_keys()
        .flatten()
        .filter_map(|id| {
            let dir: String = installs
                .open_subkey(&id)
                .ok()?
                .get_value("InstallDir")
                .ok()?;
            std::path::Path::new(dir.trim()).is_dir().then_some(())?;
            game_from(&id, &dir)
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
    fn names_and_ids() {
        assert_eq!(
            name_from_dir("D:/Games/Ubisoft/Far Cry 5/").as_deref(),
            Some("Far Cry 5")
        );
        assert_eq!(
            name_from_dir(r"C:\Ubisoft\Rayman Legends").as_deref(),
            Some("Rayman Legends")
        );
        assert_eq!(name_from_dir("C:/"), None);
        let g = game_from("5059", "C:/Games/Ubisoft/Rayman Legends/").unwrap();
        assert_eq!(g.launch, Launch::Uri("uplay://launch/5059/0".into()));
        assert!(game_from("abc", "C:/x/y").is_none());
    }
}

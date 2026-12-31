//! Epic Games: JSON manifests in `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests\*.item`.
//! (On Linux, Epic games come through Heroic: see `heroic.rs`.)

use super::{Art, Game, Launch};
use serde_json::Value;

/// Turns a `.item` manifest into a game, skipping DLC and incomplete installs.
#[cfg_attr(not(windows), allow(dead_code))] // on Linux only the tests use it, for now
pub fn parse_manifest(json: &str) -> Option<Game> {
    let v: Value = serde_json::from_str(json).ok()?;
    let s = |k: &str| v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
    let name = s("DisplayName")?;
    let app = s("AppName")?;
    let ns = s("CatalogNamespace")?;
    let item = s("CatalogItemId")?;
    if v.get("bIsIncompleteInstall").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    if let Some(main) = s("MainGameAppName") {
        if main != app {
            return None; // DLC / add-on
        }
    }
    Some(Game {
        id: format!("epic:{app}"),
        name: name.to_string(),
        art: Art::default(),
        last_played: 0,
        platform: "Epic".into(),
        launch: Launch::Uri(format!(
            "com.epicgames.launcher://apps/{ns}%3A{item}%3A{app}?action=launch&silent=true"
        )),
    })
}

/// Turns a desktop or Start menu `.url` shortcut made by Epic into a game. Used when there is
/// no manifest for it.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse_shortcut(file_stem: &str, text: &str) -> Option<Game> {
    let url = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("URL="))
        .filter(|u| u.starts_with("com.epicgames.launcher://apps/"))?;
    let path = url.strip_prefix("com.epicgames.launcher://apps/")?;
    let path = path.split('?').next()?;
    // "namespace:item:app" (the colons may be escaped), or just "app".
    let app = path.replace("%3A", ":");
    let app = app.rsplit(':').next().filter(|a| !a.is_empty())?;
    Some(Game {
        id: format!("epic:{app}"),
        name: file_stem.to_string(),
        art: Art::default(),
        last_played: 0,
        platform: "Epic".into(),
        launch: Launch::Uri(format!(
            "com.epicgames.launcher://apps/{path}?action=launch&silent=true"
        )),
    })
}

/// Adds the games found only through shortcuts; a manifest wins (it has the proper name).
#[cfg_attr(not(windows), allow(dead_code))]
fn merge(games: &mut Vec<Game>, shortcuts: impl IntoIterator<Item = Game>) {
    for g in shortcuts {
        if !games.iter().any(|o| o.id == g.id) {
            games.push(g);
        }
    }
}

#[cfg(windows)]
fn shortcuts() -> Vec<Game> {
    use std::path::PathBuf;
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let start = r"Microsoft\Windows\Start Menu\Programs";
    [
        env("USERPROFILE").map(|h| h.join("Desktop")),
        env("USERPROFILE").map(|h| h.join(r"OneDrive\Desktop")),
        env("PUBLIC").map(|p| p.join("Desktop")),
        env("APPDATA").map(|p| p.join(start)),
        env("ProgramData").map(|p| p.join(start)),
    ]
    .into_iter()
    .flatten()
    .filter_map(|d| std::fs::read_dir(d).ok())
    .flat_map(|rd| rd.flatten().map(|e| e.path()))
    .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("url")))
    .filter_map(|p| {
        let text = std::fs::read_to_string(&p).ok()?;
        parse_shortcut(&p.file_stem()?.to_string_lossy(), &text)
    })
    .collect()
}

#[cfg(windows)]
pub fn scan() -> Vec<Game> {
    let mut games = manifests();
    merge(&mut games, shortcuts());
    games
}

#[cfg(windows)]
fn manifests() -> Vec<Game> {
    use std::path::PathBuf;
    let Some(pd) = std::env::var_os("ProgramData") else {
        return Vec::new();
    };
    let dir = PathBuf::from(pd).join(r"Epic\EpicGamesLauncher\Data\Manifests");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "item"))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .filter_map(|t| parse_manifest(&t))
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
    fn valid_game() {
        let g = parse_manifest(
            r#"{ "bIsIncompleteInstall": false, "DisplayName": "Alan Wake 2 é", "AppName": "Dove",
                 "MainGameAppName": "Dove", "CatalogNamespace": "ns1", "CatalogItemId": "item1" }"#,
        )
        .unwrap();
        assert_eq!(g.name, "Alan Wake 2 é");
        assert_eq!(
            g.launch.to_string(),
            "com.epicgames.launcher://apps/ns1%3Aitem1%3ADove?action=launch&silent=true"
        );
    }

    #[test]
    fn game_from_shortcut() {
        let text = "[InternetShortcut]\r\nURL=com.epicgames.launcher://apps/ns:item:app1?action=launch\r\n";
        let g = parse_shortcut("DOOMBLADE", text).unwrap();
        assert_eq!((g.id.as_str(), g.name.as_str()), ("epic:app1", "DOOMBLADE"));
        assert_eq!(
            g.launch.to_string(),
            "com.epicgames.launcher://apps/ns:item:app1?action=launch&silent=true"
        );
        let mut games = vec![g.clone()];
        merge(&mut games, [g]);
        assert_eq!(games.len(), 1);
        assert!(parse_shortcut("Web", "URL=https://example.com").is_none());
    }

    #[test]
    fn skips_dlc_and_incomplete() {
        assert!(parse_manifest(
            r#"{ "DisplayName": "DLC", "AppName": "D1", "MainGameAppName": "Dove",
                                    "CatalogNamespace": "x", "CatalogItemId": "y" }"#
        )
        .is_none());
        assert!(parse_manifest(
            r#"{ "bIsIncompleteInstall": true, "DisplayName": "A medias", "AppName": "H",
                                    "CatalogNamespace": "x", "CatalogItemId": "y" }"#
        )
        .is_none());
        assert!(parse_manifest("not json").is_none());
    }
}

//! Epic Games. Older launchers: JSON manifests in
//! `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests\*.item`. Newer ones: an append-only log in
//! `%LOCALAPPDATA%\com.epicgames.eglv2\installations.jsonl`.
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

/// Reads `installations.jsonl`. Each line is one state of an installation; the last one wins.
/// It has no display name, so the install folder's name is used.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse_installations(text: &str) -> Vec<Game> {
    let mut latest: Vec<(String, Value)> = Vec::new();
    for v in text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
    {
        let Some(id) = v.get("installationId").and_then(Value::as_str) else {
            continue; // the header line
        };
        let id = id.to_string();
        // An update writes an incomplete line first: keep showing the installed game.
        if v.get("complete").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        match latest.iter_mut().find(|(i, _)| *i == id) {
            Some(e) => e.1 = v,
            None => latest.push((id, v)),
        }
    }
    latest
        .iter()
        .filter_map(|(_, v)| installed_game(v))
        .collect()
}

#[cfg_attr(not(windows), allow(dead_code))]
fn installed_game(v: &Value) -> Option<Game> {
    let s = |k: &str| v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
    if s("parentInstallationId").is_some() {
        return None; // prerequisite or add-on of another install
    }
    let (ns, item, app) = (s("namespace")?, s("itemId")?, s("artifactId")?);
    let name = s("dir")?
        .trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .filter(|n| !n.is_empty())?;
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

/// The installations still on disk (an uninstalled game may stay in the log).
#[cfg(windows)]
fn installations() -> Vec<Game> {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        return Vec::new();
    };
    let file = std::path::PathBuf::from(local).join(r"com.epicgames.eglv2\installations.jsonl");
    let Ok(text) = std::fs::read_to_string(file) else {
        return Vec::new();
    };
    let present: String = text
        .lines()
        .filter(|l| {
            serde_json::from_str::<Value>(l).is_ok_and(|v| {
                v.get("dir")
                    .and_then(Value::as_str)
                    .is_some_and(|d| std::path::Path::new(d).join(".egstore").is_dir())
            })
        })
        .collect::<Vec<_>>()
        .join("\n");
    parse_installations(&present)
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
    // Last: a shortcut has the game's proper name, this log only has its folder.
    merge(&mut games, installations());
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
    fn new_launcher_log() {
        let text = concat!(
            r#"{"version":1,"entries":0}"#,
            "\n",
            r#"{"installationId":"a","complete":false,"namespace":"n","itemId":"i","artifactId":"app","dir":"D:\\Games\\Alan Wake 2"}"#,
            "\n",
            r#"{"installationId":"a","complete":true,"namespace":"n","itemId":"i","artifactId":"app","dir":"D:\\Games\\Alan Wake 2"}"#,
            "\n",
            r#"{"installationId":"b","complete":true,"parentInstallationId":"a","namespace":"n","itemId":"j","artifactId":"pre","dir":"D:\\Games\\Pre"}"#,
        );
        let games = parse_installations(text);
        assert_eq!(games.len(), 1);
        assert_eq!(
            (games[0].id.as_str(), games[0].name.as_str()),
            ("epic:app", "Alan Wake 2")
        );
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

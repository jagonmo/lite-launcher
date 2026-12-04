//! Games and apps added by hand in `games.json`.
//!
//! ```json
//! { "games": [
//!   { "name": "Moonlight", "path": "C:\\Program Files\\Moonlight Game Streaming\\Moonlight.exe" },
//!   { "name": "Cartridges", "path": "flatpak", "args": ["run", "page.kramo.Cartridges"], "platform": "App" },
//!   { "path": "D:\\Games\\MyGame\\game.exe", "workdir": "D:\\Games\\MyGame" }
//! ] }
//! ```
//! `name` is optional (the file name is used), as are `args`, `workdir` and
//! `platform` (default "PC"). If `path` contains `://` it is treated as a URI.

use super::{Art, Game, Launch};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_PLATFORM: &str = "PC";

/// Readable name from a path: `C:\Games\Hollow Knight.exe` -> `Hollow Knight`.
pub fn name_from_path(path: &str) -> String {
    let p = Path::new(path);
    p.file_stem()
        .or_else(|| p.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.to_string())
}

fn entry_to_game(e: &Value) -> Option<Game> {
    let path = e
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let name = e
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| name_from_path(path));
    let platform = e
        .get("platform")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_PLATFORM)
        .to_string();
    let launch = if path.contains("://") {
        Launch::Uri(path.to_string())
    } else {
        // "args": ["--a", "b c"]  (recommended)  or  "args": "--a --b"  (split on spaces)
        let args = match e.get("args") {
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect(),
            Some(Value::String(s)) => s.split_whitespace().map(String::from).collect(),
            _ => Vec::new(),
        };
        let workdir = e
            .get("workdir")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        Launch::Exec {
            program: path.to_string(),
            args,
            workdir,
        }
    };
    // Optional art: "cover", "hero", "logo" (paths to JPG/PNG images).
    let img = |k: &str| {
        e.get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    };
    let art = Art {
        cover: img("cover"),
        hero: img("hero"),
        logo: img("logo"),
    };
    let id = format!("pc:{launch}");
    Some(Game {
        id,
        name,
        platform,
        launch,
        art,
        last_played: 0,
    })
}

/// Accepts `{ "games": [...] }` or a bare `[...]`. Invalid entries are ignored.
pub fn parse(json: &str) -> Vec<Game> {
    let Ok(v) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let list = match &v {
        Value::Array(a) => a,
        _ => match v.get("games").and_then(Value::as_array) {
            Some(a) => a,
            None => return Vec::new(),
        },
    };
    list.iter().filter_map(entry_to_game).collect()
}

/// Reads the file if it exists; if it is missing or broken, there are no manual games.
pub fn load(config: &Path) -> Vec<Game> {
    fs::read_to_string(config)
        .map(|t| parse(&t))
        .unwrap_or_default()
}

/// Adds an entry (without duplicating paths) and saves. Returns the added name.
pub fn add(config: &Path, path: &str, name: Option<&str>) -> Result<String, String> {
    let path = path.trim();
    if path.is_empty() {
        return Err("empty path".into());
    }
    let mut root: Value = match fs::read_to_string(config) {
        Ok(t) => serde_json::from_str(&t)
            .map_err(|e| format!("{} is not valid JSON: {e}", config.display()))?,
        Err(_) => json!({ "games": [] }),
    };
    if root.is_array() {
        root = json!({ "games": root });
    }
    let games = root
        .as_object_mut()
        .ok_or("unexpected format")?
        .entry("games")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or("\"games\" must be a list")?;

    let name = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| name_from_path(path));
    if games
        .iter()
        .any(|g| g.get("path").and_then(Value::as_str) == Some(path))
    {
        return Ok(name); // already there
    }
    games.push(json!({ "name": name, "path": path }));

    if let Some(dir) = config.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    fs::write(config, text + "\n").map_err(|e| format!("{}: {e}", config.display()))?;
    Ok(name)
}

/// Removes every entry with this `path`. Returns whether something was removed.
pub fn remove(config: &Path, path: &str) -> Result<bool, String> {
    let text = fs::read_to_string(config).map_err(|e| format!("{}: {e}", config.display()))?;
    let mut root: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{} is not valid JSON: {e}", config.display()))?;
    let list = match &mut root {
        Value::Array(a) => a,
        v => match v.get_mut("games").and_then(Value::as_array_mut) {
            Some(a) => a,
            None => return Ok(false),
        },
    };
    let before = list.len();
    list.retain(|g| g.get("path").and_then(Value::as_str).map(str::trim) != Some(path.trim()));
    if list.len() == before {
        return Ok(false);
    }
    let text = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    fs::write(config, text + "\n").map_err(|e| format!("{}: {e}", config.display()))?;
    Ok(true)
}

/// Path that identifies a manual entry in `games.json` (to remove it), if the game is one.
pub fn entry_path(g: &Game) -> Option<&str> {
    if !g.id.starts_with("pc:") {
        return None;
    }
    match &g.launch {
        Launch::Exec { program, .. } => Some(program),
        Launch::Uri(u) => Some(u),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_entries() {
        let g = parse(
            r#"{ "games": [
                { "name": "Moonlight", "path": "C:\\Apps\\Moonlight.exe" },
                { "name": "Cartridges", "path": "flatpak", "args": ["run", "page.kramo.Cartridges"], "platform": "App" },
                { "path": "/opt/games/My Game.x86_64", "args": "--fullscreen --vsync", "workdir": "/opt/games" },
                { "name": "Steam BP", "path": "steam://open/bigpicture" },
                { "name": "no path" },
                "basura"
            ] }"#,
        );
        assert_eq!(g.len(), 4);
        assert_eq!(g[0].platform, "PC");
        assert_eq!(
            g[1].launch,
            Launch::Exec {
                program: "flatpak".into(),
                args: vec!["run".into(), "page.kramo.Cartridges".into()],
                workdir: None
            }
        );
        assert_eq!(g[1].platform, "App");
        assert_eq!(g[2].name, "My Game");
        assert_eq!(
            g[2].launch,
            Launch::Exec {
                program: "/opt/games/My Game.x86_64".into(),
                args: vec!["--fullscreen".into(), "--vsync".into()],
                workdir: Some(PathBuf::from("/opt/games"))
            }
        );
        assert_eq!(g[3].launch, Launch::Uri("steam://open/bigpicture".into()));
    }

    #[test]
    fn bare_list_and_invalid_json() {
        assert_eq!(parse(r#"[ { "path": "x.exe" } ]"#)[0].name, "x");
        assert!(parse("{ not json").is_empty());
        assert!(parse(r#"{ "otra": 1 }"#).is_empty());
    }

    #[test]
    fn add_creates_file_and_does_not_duplicate() {
        let dir = std::env::temp_dir().join(format!("ll_custom_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cfg = dir.join("sub").join("games.json");

        assert_eq!(add(&cfg, "/games/Celeste.exe", None).unwrap(), "Celeste");
        assert_eq!(
            add(&cfg, "/apps/moonlight", Some("Moonlight")).unwrap(),
            "Moonlight"
        );
        add(&cfg, "/games/Celeste.exe", None).unwrap(); // repeated
        let games = load(&cfg);
        assert_eq!(
            games.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
            vec!["Celeste", "Moonlight"]
        );

        fs::write(&cfg, "{ roto").unwrap();
        assert!(add(&cfg, "/x", None).is_err()); // does not overwrite a file the user broke
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn remove_keeps_other_entries_and_keys() {
        let dir = std::env::temp_dir().join(format!("ll-remove-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("games.json");
        fs::write(
            &cfg,
            r#"{ "games": [ {"path": "/a"}, {"path": "/b", "name": "B"} ], "note": 1 }"#,
        )
        .unwrap();
        assert!(remove(&cfg, "/a").unwrap());
        assert!(!remove(&cfg, "/zzz").unwrap());
        let v: Value = serde_json::from_str(&fs::read_to_string(&cfg).unwrap()).unwrap();
        assert_eq!(v["games"].as_array().unwrap().len(), 1);
        assert_eq!(v["note"], 1);
        let g = &load(&cfg)[0];
        assert_eq!(entry_path(g), Some("/b"));
        fs::remove_dir_all(&dir).unwrap();
    }
}

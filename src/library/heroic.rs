//! Heroic Games Launcher (Linux / SteamOS): the usual way to play Epic, GOG and Amazon games
//! there. Reads Heroic's lists of installed games and launches them through Heroic with
//! `heroic://launch?appName=<id>&runner=<runner>`. On Windows those stores have their own
//! sources, so this one only scans on Linux.

use super::{Art, Game, Launch};
use serde_json::Value;

fn game(runner: &str, app: &str, name: &str) -> Option<Game> {
    let (app, name) = (app.trim(), name.trim());
    if app.is_empty() || name.is_empty() {
        return None;
    }
    let platform = match runner {
        "legendary" => "Epic",
        "gog" => "GOG",
        "nile" => "Amazon",
        _ => "Heroic",
    };
    Some(Game {
        id: format!("heroic:{runner}:{app}"),
        name: name.to_string(),
        platform: platform.into(),
        launch: Launch::Uri(format!("heroic://launch?appName={app}&runner={runner}")),
        art: Art::default(),
        last_played: 0,
    })
}

/// Last folder of an install path, as a fallback name.
fn folder_name(path: &str) -> String {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .to_string()
}

fn not_dlc(v: &Value) -> bool {
    v.get("is_dlc").and_then(Value::as_bool) != Some(true)
}

/// Legendary's `installed.json`: an object keyed by app name with `title` and `is_dlc`.
#[cfg_attr(windows, allow(dead_code))]
pub fn parse_legendary(json: &str) -> Vec<Game> {
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    map.iter()
        .filter(|(_, v)| not_dlc(v))
        .filter_map(|(k, v)| {
            let title = v.get("title").and_then(Value::as_str).unwrap_or(k);
            game("legendary", k, title)
        })
        .collect()
}

/// `gog_store/installed.json` (`{"installed":[{appName, install_path, is_dlc}]}`). Titles come
/// from Heroic's GOG library cache (`{"games":[{app_name, title}]}`) when there is one.
#[cfg_attr(windows, allow(dead_code))]
pub fn parse_gog(installed: &str, library: Option<&str>) -> Vec<Game> {
    let Ok(v) = serde_json::from_str::<Value>(installed) else {
        return Vec::new();
    };
    let lib: Option<Value> = library.and_then(|l| serde_json::from_str(l).ok());
    let title_of = |id: &str| -> Option<String> {
        lib.as_ref()?
            .get("games")?
            .as_array()?
            .iter()
            .find(|g| g.get("app_name").and_then(Value::as_str) == Some(id))?
            .get("title")?
            .as_str()
            .map(str::to_owned)
    };
    let Some(list) = v.get("installed").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter(|g| not_dlc(g))
        .filter_map(|g| {
            let id = g.get("appName").and_then(Value::as_str)?;
            let path = g.get("install_path").and_then(Value::as_str).unwrap_or("");
            let name = title_of(id).unwrap_or_else(|| folder_name(path));
            game("gog", id, &name)
        })
        .collect()
}

/// Nile's (Amazon) `installed.json`: `[{"id", "path"}]`; the name comes from the folder.
#[cfg_attr(windows, allow(dead_code))]
pub fn parse_nile(json: &str) -> Vec<Game> {
    let Ok(Value::Array(list)) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|g| {
            let id = g.get("id").and_then(Value::as_str)?;
            let path = g.get("path").and_then(Value::as_str).unwrap_or("");
            game("nile", id, &folder_name(path))
        })
        .collect()
}

#[cfg(not(windows))]
pub fn scan() -> Vec<Game> {
    use std::path::PathBuf;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|h| h.join(".config")));
    // Native/AppImage install first, then the Flatpak one (the usual on SteamOS).
    let roots = [
        config.map(|c| c.join("heroic")),
        home.map(|h| h.join(".var/app/com.heroicgameslauncher.hgl/config/heroic")),
    ];
    let read = |p: PathBuf| std::fs::read_to_string(p).ok();
    let mut out: Vec<Game> = Vec::new();
    for root in roots.into_iter().flatten().filter(|r| r.is_dir()) {
        let mut found = Vec::new();
        if let Some(t) = read(root.join("legendaryConfig/legendary/installed.json")) {
            found.extend(parse_legendary(&t));
        }
        if let Some(t) = read(root.join("gog_store/installed.json")) {
            let lib = read(root.join("store_cache/gog_library.json"))
                .or_else(|| read(root.join("gog_store/library.json")));
            found.extend(parse_gog(&t, lib.as_deref()));
        }
        if let Some(t) = read(root.join("nile_config/nile/installed.json")) {
            found.extend(parse_nile(&t));
        }
        for g in found {
            if !out.iter().any(|o| o.id == g.id) {
                out.push(g);
            }
        }
    }
    out
}

#[cfg(windows)]
pub fn scan() -> Vec<Game> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legendary_list_skips_dlc() {
        let j = r#"{"Fortnite":{"app_name":"Fortnite","title":"Fortnite","is_dlc":false},
                    "Addon1":{"app_name":"Addon1","title":"Some DLC","is_dlc":true}}"#;
        let g = parse_legendary(j);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].id, "heroic:legendary:Fortnite");
        assert_eq!(g[0].platform, "Epic");
        assert_eq!(
            g[0].launch,
            Launch::Uri("heroic://launch?appName=Fortnite&runner=legendary".into())
        );
        assert!(parse_legendary("not json").is_empty());
    }

    #[test]
    fn gog_titles_from_library_or_folder() {
        let inst = r#"{"installed":[
            {"appName":"1207658924","install_path":"/home/deck/Games/Heroic/Unreal Gold","is_dlc":false},
            {"appName":"1456460669","install_path":"/home/deck/Games/Heroic/Baldurs Gate 3/"}]}"#;
        let lib = r#"{"games":[{"app_name":"1456460669","title":"Baldur's Gate 3"}]}"#;
        let g = parse_gog(inst, Some(lib));
        assert_eq!(g[0].name, "Unreal Gold");
        assert_eq!(g[1].name, "Baldur's Gate 3");
        assert_eq!(g[1].platform, "GOG");
        assert_eq!(parse_gog(inst, None)[1].name, "Baldurs Gate 3");
    }

    #[test]
    fn nile_names_from_folder() {
        let g = parse_nile(
            r#"[{"id":"amzn1.adg.product.abc","path":"/home/deck/Games/Heroic/Fallout 3"}]"#,
        );
        assert_eq!(g[0].name, "Fallout 3");
        assert_eq!(g[0].platform, "Amazon");
        assert!(parse_nile("{}").is_empty());
    }
}

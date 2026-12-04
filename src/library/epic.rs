//! Epic Games: manifests JSON en `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests\*.item`.
//! (En Linux, Epic se integrará más adelante vía Heroic.)

use super::{Art, Game, Launch};
use serde_json::Value;

/// Convierte un manifest `.item` en un juego, descartando DLC e instalaciones incompletas.
#[cfg_attr(not(windows), allow(dead_code))] // en Linux solo lo usan las pruebas, por ahora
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

#[cfg(windows)]
pub fn scan() -> Vec<Game> {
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
    fn juego_valido() {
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
    fn descarta_dlc_e_incompletos() {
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
        assert!(parse_manifest("no es json").is_none());
    }
}

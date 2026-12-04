//! EA app games. The EA app's own list is encrypted per machine, so games are found the way
//! other launchers do it: entries in Windows' "installed programs" whose folder has
//! `__Installer\installerdata.xml`. They are launched through the EA app with the content id
//! from that file (`origin2://game/launch?offerIds=<id>`).

use super::{Art, Game, Launch};

/// First `<contentID>` in an `installerdata.xml`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn content_id(xml: &str) -> Option<String> {
    let start = xml.find("<contentID>")? + "<contentID>".len();
    let rest = &xml[start..];
    let id = rest[..rest.find("</contentID>")?].trim();
    (!id.is_empty()).then(|| id.to_string())
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn game_from(name: &str, content_id: &str) -> Option<Game> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    Some(Game {
        id: format!("ea:{content_id}"),
        name: name.to_string(),
        platform: "EA".into(),
        launch: Launch::Uri(format!("origin2://game/launch?offerIds={content_id}")),
        art: Art::default(),
        last_played: 0,
    })
}

#[cfg(windows)]
pub fn scan() -> Vec<Game> {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let mut out: Vec<Game> = Vec::new();
    for path in [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ] {
        let Ok(list) = hklm.open_subkey(path) else {
            continue;
        };
        for k in list.enum_keys().flatten() {
            let Ok(key) = list.open_subkey(&k) else {
                continue;
            };
            let loc: String = key.get_value("InstallLocation").unwrap_or_default();
            if loc.trim().is_empty() {
                continue;
            }
            let xml = std::path::Path::new(loc.trim())
                .join("__Installer")
                .join("installerdata.xml");
            let Some(id) = std::fs::read_to_string(&xml)
                .ok()
                .and_then(|t| content_id(&t))
            else {
                continue;
            };
            let name: String = key.get_value("DisplayName").unwrap_or_default();
            if let Some(g) = game_from(&name, &id) {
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
    fn reads_content_id() {
        let x = "<DiPManifest><contentIDs><contentID>71715</contentID><contentID>71716</contentID></contentIDs></DiPManifest>";
        assert_eq!(content_id(x).as_deref(), Some("71715"));
        assert_eq!(content_id("<x/>"), None);
        let g = game_from("Unravel", "71715").unwrap();
        assert_eq!(
            g.launch,
            Launch::Uri("origin2://game/launch?offerIds=71715".into())
        );
        assert!(game_from(" ", "1").is_none());
    }
}

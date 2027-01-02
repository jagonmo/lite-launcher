//! Xbox app / Game Pass PC games: folders `<drive>:\XboxGames\<game>\Content` with a
//! `MicrosoftGame.config` manifest. They are launched through the shell with
//! `shell:AppsFolder\<package family name>!<app id>`.

use super::{Art, Game, Launch};
#[cfg(windows)]
use std::path::Path;

/// What LiteLauncher needs from a `MicrosoftGame.config`.
#[derive(Debug, Default, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Manifest {
    /// Package identity name (`41336PublisherName.ExampleGame`).
    pub identity: String,
    /// Application id of the first executable (`Game`).
    pub app_id: String,
    /// Display name (empty if it is an `ms-resource:` reference).
    pub name: String,
    /// Images relative to the Content folder: square logo and splash screen.
    pub logo: Option<String>,
    pub splash: Option<String>,
}

/// Value of `attr` in the first `<tag …>` element of an XML text (no full XML parser needed).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn xml_attr(text: &str, tag: &str, attr: &str) -> Option<String> {
    let start = text.find(&format!("<{tag}"))?;
    let rest = &text[start..];
    let end = rest.find('>')?;
    let el = &rest[..end];
    let key = format!("{attr}=\"");
    let mut from = 0;
    // The attribute name must start after whitespace ("Name" must not match "DisplayName").
    while let Some(i) = el[from..].find(&key) {
        let at = from + i;
        if at > 0 && el.as_bytes()[at - 1].is_ascii_whitespace() {
            let v = &el[at + key.len()..];
            return Some(v[..v.find('"')?].trim().to_string());
        }
        from = at + key.len();
    }
    None
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse_manifest(text: &str) -> Option<Manifest> {
    let identity = xml_attr(text, "Identity", "Name")?;
    let app_id = xml_attr(text, "Executable", "Id").unwrap_or_else(|| "Game".into());
    let name = xml_attr(text, "Executable", "OverrideDisplayName")
        .filter(|n| !n.starts_with("ms-resource:") && !n.is_empty())
        .or_else(|| xml_attr(text, "ShellVisuals", "DefaultDisplayName"))
        .filter(|n| !n.starts_with("ms-resource:"))
        .unwrap_or_default();
    let logo = ["Square480x480Logo", "Square150x150Logo", "StoreLogo"]
        .iter()
        .find_map(|a| xml_attr(text, "ShellVisuals", a))
        .filter(|s| !s.is_empty());
    let splash = xml_attr(text, "ShellVisuals", "SplashScreenImage").filter(|s| !s.is_empty());
    Some(Manifest {
        identity,
        app_id,
        name,
        logo,
        splash,
    })
}

/// `Name_1.2.3.0_x64__8wekyb3d8bbwe` → `Name_8wekyb3d8bbwe` (package family name).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn family_name(full_name: &str) -> Option<String> {
    let (left, publisher) = full_name.rsplit_once("__")?;
    let name = left.split('_').next()?;
    (!name.is_empty() && !publisher.is_empty()).then(|| format!("{name}_{publisher}"))
}

/// The game for a manifest, given its Content folder, package family name and a fallback name.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn to_game(m: &Manifest, family: &str, folder_name: &str, content: &std::path::Path) -> Game {
    let name = if m.name.is_empty() {
        folder_name.to_string()
    } else {
        m.name.clone()
    };
    Game {
        id: format!("xbox:{}", m.identity),
        name,
        platform: "Xbox".into(),
        launch: Launch::Exec {
            program: "explorer.exe".into(),
            args: vec![format!("shell:AppsFolder\\{family}!{}", m.app_id)],
            workdir: None,
        },
        art: Art {
            cover: m.logo.as_ref().map(|l| content.join(l)),
            hero: m.splash.as_ref().map(|s| content.join(s)),
            logo: None,
        },
        last_played: 0,
    }
}

/// Installed package full names (`Name_Version_Arch__PublisherId`) from the user's registry.
#[cfg(windows)]
pub fn installed_packages() -> Vec<String> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(
            r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages",
        )
        .map(|k| k.enum_keys().flatten().collect())
        .unwrap_or_default()
}

#[cfg(windows)]
pub fn scan() -> Vec<Game> {
    let packages = installed_packages();
    let mut out = Vec::new();
    for d in b'C'..=b'Z' {
        let root = format!("{}:\\XboxGames", d as char);
        let Ok(rd) = std::fs::read_dir(Path::new(&root)) else {
            continue;
        };
        for e in rd.flatten() {
            let content = e.path().join("Content");
            let Ok(text) = std::fs::read_to_string(content.join("MicrosoftGame.config")) else {
                continue;
            };
            let Some(m) = parse_manifest(&text) else {
                continue;
            };
            let prefix = format!("{}_", m.identity);
            // Only games that are registered (installed for this user) can be launched.
            let Some(family) = packages
                .iter()
                .find(|p| p.starts_with(&prefix))
                .and_then(|p| family_name(p))
            else {
                continue;
            };
            let folder = e.file_name().to_string_lossy().into_owned();
            out.push(to_game(&m, &family, &folder, &content));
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

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<Game configVersion="1">
  <Identity Name="41336PublisherName.ExampleGame" Publisher="CN=A4954634" Version="1.6.0.0"/>
  <ExecutableList>
    <Executable Name="ExampleGame.exe" TargetDeviceFamily="PC" Id="Game"/>
  </ExecutableList>
  <ShellVisuals DefaultDisplayName="Example Game" PublisherDisplayName="Publisher"
                Square480x480Logo="Square480x480Logo.png" Square150x150Logo="Logo.png"
                StoreLogo="StoreLogo.png" SplashScreenImage="SplashScreen.png"/>
</Game>"#;

    #[test]
    fn reads_manifest() {
        let m = parse_manifest(SAMPLE).unwrap();
        assert_eq!(m.identity, "41336PublisherName.ExampleGame");
        assert_eq!(m.app_id, "Game");
        assert_eq!(m.name, "Example Game");
        assert_eq!(m.logo.as_deref(), Some("Square480x480Logo.png"));
        assert_eq!(m.splash.as_deref(), Some("SplashScreen.png"));
    }

    #[test]
    fn resource_names_fall_back_to_the_folder() {
        let t = SAMPLE.replace("Example Game", "ms-resource:ApplicationDisplayName");
        let m = parse_manifest(&t).unwrap();
        assert_eq!(m.name, "");
        let g = to_game(
            &m,
            "Fam_abc",
            "Example Game Folder",
            std::path::Path::new("C:/x"),
        );
        assert_eq!(g.name, "Example Game Folder");
        assert_eq!(
            g.launch,
            Launch::Exec {
                program: "explorer.exe".into(),
                args: vec!["shell:AppsFolder\\Fam_abc!Game".into()],
                workdir: None
            }
        );
    }

    #[test]
    fn family_names() {
        assert_eq!(
            family_name("BethesdaSoftworks.SkyrimSE-PC_1.0.0.0_x64__3275kfvn8vcwc").as_deref(),
            Some("BethesdaSoftworks.SkyrimSE-PC_3275kfvn8vcwc")
        );
        assert_eq!(family_name("NoPublisher_1.0"), None);
    }

    #[test]
    fn attribute_names_are_exact() {
        let t = r#"<ShellVisuals DefaultDisplayName="A" Name="B"/>"#;
        assert_eq!(xml_attr(t, "ShellVisuals", "Name").as_deref(), Some("B"));
        assert_eq!(xml_attr(t, "ShellVisuals", "Missing"), None);
    }
}

//! Steam: `libraryfolders.vdf` -> `steamapps/appmanifest_*.acf`.

use super::{vdf, Art, Game, Launch};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Things Steam installs that are not games.
fn is_tool(appid: &str, name: &str) -> bool {
    const IDS: &[&str] = &[
        "228980",  // Steamworks Common Redistributables
        "1070560", // Steam Linux Runtime 1.0 (scout)
        "1391110", // Steam Linux Runtime 2.0 (soldier)
        "1628350", // Steam Linux Runtime 3.0 (sniper)
        "1493710", // Proton Experimental
        "1826330", // Proton EasyAntiCheat Runtime
        "1161040", // Proton BattlEye Runtime
    ];
    IDS.contains(&appid)
        || name.starts_with("Proton ")
        || name.starts_with("Steam Linux Runtime")
        || name.contains("Redistributables")
}

fn library_dirs(root: &Path) -> Vec<PathBuf> {
    let mut libs = vec![root.to_path_buf()];
    if let Ok(text) = fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
        libs.extend(vdf::values(&text, "path").into_iter().map(PathBuf::from));
    }
    libs
}

/// Finds an art file in Steam's cache. There are two layouts depending on the client
/// version: flat (`librarycache/620_library_600x900.jpg`) and per folder
/// (`librarycache/620/library_600x900.jpg`, sometimes inside a hashed subfolder).
fn find_in_cache(cache: &Path, appid: &str, names: &[&str]) -> Option<PathBuf> {
    for n in names {
        let flat = cache.join(format!("{appid}_{n}"));
        if flat.is_file() {
            return Some(flat);
        }
    }
    let dir = cache.join(appid);
    for n in names {
        let p = dir.join(n);
        if p.is_file() {
            return Some(p);
        }
    }
    let subdirs = fs::read_dir(&dir).ok()?;
    for sub in subdirs.flatten().filter(|e| e.path().is_dir()) {
        for n in names {
            let p = sub.path().join(n);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub fn find_art(root: &Path, appid: &str) -> Art {
    let cache = root.join("appcache").join("librarycache");
    Art {
        cover: find_in_cache(
            &cache,
            appid,
            &[
                "library_600x900_2x.jpg",
                "library_600x900.jpg",
                "library_capsule_2x.jpg",
                "library_capsule.jpg",
            ],
        ),
        hero: find_in_cache(
            &cache,
            appid,
            &["library_hero.jpg", "library_hero_2x.jpg", "header.jpg"],
        ),
        logo: find_in_cache(&cache, appid, &["logo.png", "logo_2x.png"]),
    }
}

pub fn scan(roots: &[PathBuf]) -> Vec<Game> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for root in roots {
        for lib in library_dirs(root) {
            let Ok(entries) = fs::read_dir(lib.join("steamapps")) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let fname = entry.file_name();
                let fname = fname.to_string_lossy();
                if !fname.starts_with("appmanifest_") || !fname.ends_with(".acf") {
                    continue;
                }
                let Ok(text) = fs::read_to_string(&path) else {
                    continue;
                };
                let (Some(appid), Some(name)) =
                    (vdf::first(&text, "appid"), vdf::first(&text, "name"))
                else {
                    continue;
                };
                let flags: u32 = vdf::first(&text, "StateFlags")
                    .and_then(|f| f.parse().ok())
                    .unwrap_or(0);
                if flags & 4 == 0 || is_tool(&appid, &name) || !seen.insert(appid.clone()) {
                    continue; // 4 = fully installed
                }
                let last_played = vdf::first(&text, "LastPlayed")
                    .and_then(|t| t.parse().ok())
                    .unwrap_or(0);
                out.push(Game {
                    id: format!("steam:{appid}"),
                    name,
                    platform: "Steam".into(),
                    launch: Launch::Uri(format!("steam://rungameid/{appid}")),
                    art: find_art(root, &appid),
                    last_played,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(p: &Path, s: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    }

    #[test]
    fn scans_several_libraries_and_filters() {
        let base = std::env::temp_dir().join(format!("ll_steam_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let root = base.join("steam");
        let lib2 = base.join("lib2");
        write(
            &root.join("steamapps/libraryfolders.vdf"),
            &format!(
                "\"libraryfolders\" {{ \"0\" {{ \"path\" \"{}\" }} \"1\" {{ \"path\" \"{}\" }} }}",
                root.display().to_string().replace('\\', "\\\\"),
                lib2.display().to_string().replace('\\', "\\\\")
            ),
        );
        write(
            &root.join("steamapps/appmanifest_620.acf"),
            r#""AppState" { "appid" "620" "name" "Portal 2" "StateFlags" "4" }"#,
        );
        write(
            &root.join("steamapps/appmanifest_228980.acf"),
            r#""AppState" { "appid" "228980" "name" "Steamworks Common Redistributables" "StateFlags" "4" }"#,
        );
        write(
            &lib2.join("steamapps/appmanifest_1145360.acf"),
            r#""AppState" { "appid" "1145360" "name" "Hades" "StateFlags" "4" }"#,
        );
        write(
            &lib2.join("steamapps/appmanifest_999.acf"),
            r#""AppState" { "appid" "999" "name" "Descargando" "StateFlags" "1026" }"#,
        );
        write(
            &lib2.join("steamapps/appmanifest_1493710.acf"),
            r#""AppState" { "appid" "1493710" "name" "Proton Experimental" "StateFlags" "4" }"#,
        );

        let mut names: Vec<_> = scan(&[root])
            .into_iter()
            .map(|g| (g.name, g.launch.to_string()))
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec![
                ("Hades".to_string(), "steam://rungameid/1145360".to_string()),
                ("Portal 2".to_string(), "steam://rungameid/620".to_string()),
            ]
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn art_in_both_layouts() {
        let base = std::env::temp_dir().join(format!("ll_art_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let cache = base.join("appcache/librarycache");
        write(&cache.join("620_library_600x900.jpg"), "x");
        write(&cache.join("620/logo.png"), "x");
        write(&cache.join("1145360/abcdef0123/library_hero.jpg"), "x");
        let a = find_art(&base, "620");
        assert!(a.cover.unwrap().ends_with("620_library_600x900.jpg"));
        assert!(a.logo.unwrap().ends_with("620/logo.png"));
        assert!(a.hero.is_none());
        let b = find_art(&base, "1145360");
        assert!(b.hero.unwrap().ends_with("abcdef0123/library_hero.jpg"));
        let _ = fs::remove_dir_all(&base);
    }
}

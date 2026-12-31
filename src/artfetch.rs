//! Art for games that have none: looked up by name in the Steam store (no account or API key)
//! and saved in the `art` folder next to `games.json`. Downloads use the system's `curl`.

use crate::library::{Art, Game};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

const CDN: &str = "https://cdn.cloudflare.steamstatic.com/steam/apps";

/// Folder of one game's downloaded art (its id made safe for a file name).
fn game_dir(root: &Path, id: &str) -> PathBuf {
    let safe: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    root.join(safe)
}

pub fn root() -> PathBuf {
    crate::platform::config_dir_in_use().join("art")
}

/// Fills the art a game is missing with what was downloaded before.
pub fn apply(games: &mut [Game], root: &Path) {
    for g in games {
        if g.art.cover.is_some() || g.art.hero.is_some() {
            continue;
        }
        let dir = game_dir(root, &g.id);
        let file = |n: &str| Some(dir.join(n)).filter(|p| p.is_file());
        g.art = Art {
            cover: file("cover.jpg"),
            hero: file("hero.jpg"),
            logo: g.art.logo.clone().or_else(|| file("logo.png")),
        };
    }
}

/// Whether to look for art now: the game has none and it has not been searched before.
pub fn wanted(g: &Game, root: &Path) -> bool {
    g.art.cover.is_none()
        && g.art.hero.is_none()
        && g.platform != "App"
        && !game_dir(root, &g.id).exists()
}

/// Only letters and digits, lowercase: "Alan Wake 2™" and "alan wake 2" are the same game.
fn normalize(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// App id of the result with exactly that name (a similar one could be another game).
fn match_appid(json: &str, name: &str) -> Option<u64> {
    let v: Value = serde_json::from_str(json).ok()?;
    let wanted = normalize(name);
    v.get("items")?.as_array()?.iter().find_map(|i| {
        let same = normalize(i.get("name")?.as_str()?) == wanted;
        same.then(|| i.get("id")?.as_u64()).flatten()
    })
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn curl(url: &str) -> Option<Vec<u8>> {
    let mut c = Command::new("curl");
    c.args(["--fail", "--silent", "--location", "--max-time", "20", url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    let out = c.output().ok()?;
    out.status.success().then_some(out.stdout)
}

/// Downloads an image, keeping it only if it is complete and really an image.
fn download(url: &str, to: &Path) -> bool {
    curl(url)
        .filter(|b| image::load_from_memory(b).is_ok())
        .is_some_and(|b| std::fs::write(to, b).is_ok())
}

/// Searches and downloads the art of a game. Returns true if something was saved. Without
/// internet nothing is recorded, so it is tried again the next time.
pub fn fetch(id: &str, name: &str, root: &Path) -> bool {
    let url = format!(
        "https://store.steampowered.com/api/storesearch/?term={}&cc=us&l=en",
        encode(name)
    );
    let Some(json) = curl(&url) else { return false };
    let dir = game_dir(root, id);
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let Some(app) = match_appid(&String::from_utf8_lossy(&json), name) else {
        return false; // searched, no such game: the empty folder avoids asking again
    };
    let mut saved = download(
        &format!("{CDN}/{app}/library_600x900_2x.jpg"),
        &dir.join("cover.jpg"),
    );
    saved |= download(
        &format!("{CDN}/{app}/library_hero.jpg"),
        &dir.join("hero.jpg"),
    ) || download(&format!("{CDN}/{app}/header.jpg"), &dir.join("hero.jpg"));
    saved |= download(&format!("{CDN}/{app}/logo.png"), &dir.join("logo.png"));
    if !saved {
        let _ = std::fs::remove_dir(&dir); // the downloads failed: try again next time
    }
    saved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_the_same_name() {
        let json = r#"{"items":[{"id":1,"name":"Hades II"},{"id":2,"name":"HADES™"}]}"#;
        assert_eq!(match_appid(json, "Hades"), Some(2));
        assert_eq!(match_appid(json, "Had"), None);
        assert_eq!(match_appid("nope", "Hades"), None);
    }

    #[test]
    fn encodes_the_search_term() {
        assert_eq!(encode("Tom & Jerry"), "Tom%20%26%20Jerry");
    }

    #[test]
    fn safe_folder_names() {
        let d = game_dir(Path::new("art"), r"pc:C:\a b.url");
        assert_eq!(d, Path::new("art").join("pc_C__a_b_url"));
    }
}

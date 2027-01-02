//! Art for games that have none: looked up by name in the Steam store (no account or API key),
//! or in what the Epic launcher knows of its games, and saved in the `art` folder next to `games.json`. Downloads use the system's `curl`.

use crate::library::{Art, Game};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

const CDN: &str = "https://cdn.cloudflare.steamstatic.com/steam/apps";

/// Left in a game's folder with the name that had no match. Renamed when the search improves
/// (it was `notfound.txt`), so that games it failed for are searched again.
const NOT_FOUND: &str = "no-match.txt";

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
        let dir = game_dir(root, &g.id);
        let file = |n: &str| Some(dir.join(n)).filter(|p| p.is_file());
        let old = std::mem::take(&mut g.art);
        g.art = Art {
            cover: old.cover.or_else(|| file("cover.jpg")),
            hero: old.hero.or_else(|| file("hero.jpg")),
            logo: old.logo.or_else(|| file("logo.png")),
        };
    }
}

/// Whether to look for art now: a cover or background is missing and it has not been searched before.
pub fn wanted(g: &Game, root: &Path) -> bool {
    (g.art.cover.is_none() || g.art.hero.is_none())
        && g.platform != "App"
        && !g.id.starts_with("demo:")
        && !searched(&game_dir(root, &g.id), &g.name)
}

/// Art was already downloaded, or this same name was not found. A new name is searched again.
fn searched(dir: &Path, name: &str) -> bool {
    ["cover.jpg", "hero.jpg", "logo.png"]
        .iter()
        .any(|f| dir.join(f).is_file())
        || std::fs::read_to_string(dir.join(NOT_FOUND)).is_ok_and(|n| n == name)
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

/// Like `match_appid`, for names taken from an Epic install folder: they may end in five random
/// characters, be cut short, or both. Only if a single game fits.
fn match_folder(json: &str, name: &str) -> Option<u64> {
    /// Five random characters that Epic adds.
    const TAIL: usize = 5;
    /// A cut name must still say this much.
    const ENOUGH: usize = 12;
    let v: Value = serde_json::from_str(json).ok()?;
    let whole: Vec<char> = normalize(name).chars().collect();
    let stem = &whole[..whole.len().saturating_sub(TAIL)];
    let fits = |title: &str| {
        let title: Vec<char> = normalize(title).chars().collect();
        let cut = |n: &[char]| n.len() >= ENOUGH && title.starts_with(n);
        (title.len() > TAIL && title == stem) || cut(&whole) || cut(stem)
    };
    let mut found = v
        .get("items")?
        .as_array()?
        .iter()
        .filter(|i| i.get("name").and_then(Value::as_str).is_some_and(fits))
        .filter_map(|i| i.get("id")?.as_u64());
    let first = found.next()?;
    found.all(|id| id == first).then_some(first)
}

/// What to search for a name whose ending may be wrong: without its last word, without the
/// last two… A few at most.
fn shorter(name: &str) -> Vec<String> {
    let words: Vec<&str> = name.split_whitespace().collect();
    (1..words.len())
        .rev()
        .take(4)
        .map(|n| words[..n].join(" "))
        .collect()
}

/// Cover and background addresses that the Epic launcher keeps for an app, from its decoded
/// catalog.
fn epic_images(catalog: &[u8], app: &str) -> (Option<String>, Option<String>) {
    let Ok(Value::Array(items)) = serde_json::from_slice(catalog) else {
        return (None, None);
    };
    let is_it = |i: &&Value| {
        let releases = i.get("releaseInfo").and_then(Value::as_array);
        releases.is_some_and(|r| {
            r.iter()
                .any(|r| r.get("appId").and_then(Value::as_str) == Some(app))
        })
    };
    let images = items
        .iter()
        .find(is_it)
        .and_then(|i| i.get("keyImages")?.as_array());
    let of = |kind: &str| {
        images?
            .iter()
            .find(|k| k.get("type").and_then(Value::as_str) == Some(kind))
            .and_then(|k| k.get("url")?.as_str())
            .filter(|u| u.starts_with("https://"))
            .map(str::to_string)
    };
    (of("DieselGameBoxTall"), of("DieselGameBox"))
}

/// Standard Base64; `None` if it is not.
fn base64(text: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0u32, 0);
    for &c in text {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' => continue,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

/// The Epic launcher's catalog, where it keeps one.
fn epic_catalog() -> Option<Vec<u8>> {
    let data = PathBuf::from(std::env::var_os("ProgramData")?);
    let file = data.join(r"Epic\EpicGamesLauncher\Data\Catalog\catcache.bin");
    base64(&std::fs::read(file).ok()?)
}

/// A Steam game already says which app it is; no need to search by name.
fn steam_id(id: &str) -> Option<u64> {
    id.strip_prefix("steam:")?.parse().ok()
}

/// Header image address given by the store. Newer games only have it at this kind of address.
fn header_url(json: &str, app: u64) -> Option<String> {
    let v: Value = serde_json::from_str(json).ok()?;
    v.get(app.to_string())?
        .get("data")?
        .get("header_image")?
        .as_str()
        .map(str::to_string)
}

fn search(name: &str) -> Option<String> {
    let url = format!(
        "https://store.steampowered.com/api/storesearch/?term={}&cc=us&l=en",
        encode(name)
    );
    curl(&url).map(|b| String::from_utf8_lossy(&b).into_owned())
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

/// Whether the cover is one the user may replace: none, or one from our own art folder.
pub fn may_choose(g: &Game, root: &Path) -> bool {
    g.art.cover.as_ref().map_or(true, |p| p.starts_with(root))
}

/// Makes `image` the cover of a game. The downloaded background and logo go, as they may
/// belong to another game; the background then shows the cover. Returns the cover's path.
pub fn choose(id: &str, image: &Path, root: &Path) -> Option<PathBuf> {
    let bytes = std::fs::read(image).ok()?;
    let picture = image::load_from_memory(&bytes).ok()?.to_rgb8();
    let dir = game_dir(root, id);
    std::fs::create_dir_all(&dir).ok()?;
    let cover = dir.join("cover.jpg");
    picture
        .save_with_format(&cover, image::ImageFormat::Jpeg)
        .ok()?;
    for old in ["hero.jpg", "logo.png"] {
        let _ = std::fs::remove_file(dir.join(old));
    }
    Some(cover)
}

/// Searches and downloads the art of a game. Returns true if something was saved. Without
/// internet nothing is recorded, so it is tried again the next time.
pub fn fetch(id: &str, name: &str, root: &Path) -> bool {
    let epic = id.strip_prefix("epic:");
    let mut found = steam_id(id);
    if found.is_none() {
        let Some(json) = search(name) else {
            return false;
        };
        found = match_appid(&json, name);
        if found.is_none() && epic.is_some() {
            found = match_folder(&json, name).or_else(|| {
                shorter(name)
                    .iter()
                    .filter_map(|t| search(t))
                    .find_map(|j| match_appid(&j, name).or_else(|| match_folder(&j, name)))
            });
        }
    }
    let images = epic.and_then(|app| Some(epic_images(&epic_catalog()?, app)));
    let (epic_cover, epic_hero) = images.unwrap_or_default();
    let dir = game_dir(root, id);
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    if found.is_none() && epic_cover.is_none() && epic_hero.is_none() {
        let _ = std::fs::write(dir.join(NOT_FOUND), name);
        crate::buttons::note(&format!("art: nothing for {name}"));
        return false; // searched, no such game: do not ask again for this name
    }
    let (cover, hero) = (dir.join("cover.jpg"), dir.join("hero.jpg"));
    let mut saved = false;
    if let Some(app) = found {
        // Older games only have the small cover.
        saved |= ["library_600x900_2x.jpg", "library_600x900.jpg"]
            .iter()
            .any(|f| download(&format!("{CDN}/{app}/{f}"), &cover));
        saved |= ["library_hero.jpg", "header.jpg"]
            .iter()
            .any(|f| download(&format!("{CDN}/{app}/{f}"), &hero));
        if !hero.is_file() {
            let url = format!("https://store.steampowered.com/api/appdetails?appids={app}");
            saved |= curl(&url)
                .and_then(|b| header_url(&String::from_utf8_lossy(&b), app))
                .is_some_and(|u| download(&u, &hero));
        }
        saved |= download(&format!("{CDN}/{app}/logo.png"), &dir.join("logo.png"));
    }
    for (url, to) in [(epic_cover, &cover), (epic_hero, &hero)] {
        saved |= !to.is_file() && url.is_some_and(|u| download(&u, to));
    }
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
    fn matches_names_from_epic_folders() {
        let json = r#"{"items":[{"id":1,"name":"Castlevania Anniversary Collection"},
            {"id":2,"name":"Castlevania Advance Collection"},{"id":3,"name":"Hades"}]}"#;
        for name in [
            "Castlevania Anniver",
            "Castlevania Annivx Kbc D",
            "Castlevania Anniversary Collectionx Kbc D",
        ] {
            assert_eq!(match_folder(json, name), Some(1), "{name}");
        }
        assert_eq!(match_folder(json, "Castlevania A"), None); // two fit
        assert_eq!(match_folder(json, "Castlevania"), None); // says too little
        assert_eq!(match_folder(json, "Hades II"), None);
        assert_eq!(shorter("A B C"), ["A B", "A"]);
    }

    #[test]
    fn images_from_the_epic_catalog() {
        let json = br#"[{"releaseInfo":[{"appId":"x"}],"keyImages":[]},
            {"releaseInfo":[{"appId":"app"}],"keyImages":[
            {"type":"DieselGameBoxTall","url":"https://e/tall.jpg"},
            {"type":"DieselGameBox","url":"http://e/wide.jpg"}]}]"#;
        let (cover, hero) = epic_images(json, "app");
        assert_eq!(cover.as_deref(), Some("https://e/tall.jpg"));
        assert_eq!(hero, None); // not https
        assert_eq!(epic_images(json, "other"), (None, None));
    }

    #[test]
    fn decodes_base64() {
        assert_eq!(base64(b"SGVsbG8=").as_deref(), Some(&b"Hello"[..]));
        assert_eq!(base64(b"SGVs\r\nbG8h").as_deref(), Some(&b"Hello!"[..]));
        assert_eq!(base64(b"no!"), None);
    }

    #[test]
    fn encodes_the_search_term() {
        assert_eq!(encode("Tom & Jerry"), "Tom%20%26%20Jerry");
    }

    #[test]
    fn steam_ids_and_header_address() {
        assert_eq!(steam_id("steam:620"), Some(620));
        assert_eq!(steam_id("epic:Dove"), None);
        let json = r#"{"620":{"data":{"header_image":"https://x/h.jpg"}}}"#;
        assert_eq!(header_url(json, 620).as_deref(), Some("https://x/h.jpg"));
        assert_eq!(header_url(json, 1), None);
    }

    #[test]
    fn a_new_name_is_searched_again() {
        let dir = std::env::temp_dir().join(format!("ll_artfetch_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!searched(&dir, "A")); // an empty folder from an older version
        std::fs::write(dir.join(NOT_FOUND), "A").unwrap();
        assert!(searched(&dir, "A"));
        assert!(!searched(&dir, "B"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn safe_folder_names() {
        let d = game_dir(Path::new("art"), r"pc:C:\a b.url");
        assert_eq!(d, Path::new("art").join("pc_C__a_b_url"));
    }

    #[test]
    fn a_chosen_cover_replaces_the_downloaded_art() {
        let root = std::env::temp_dir().join(format!("litegame-cover-{}", std::process::id()));
        let dir = game_dir(&root, "pc:a");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("hero.jpg"), b"old").unwrap();
        let source = root.join("pick.png");
        image::RgbaImage::new(4, 6).save(&source).unwrap();
        assert_eq!(choose("pc:a", &source, &root), Some(dir.join("cover.jpg")));
        assert!(!dir.join("hero.jpg").exists());
        assert!(image::open(dir.join("cover.jpg")).is_ok());
        std::fs::write(&source, b"not an image").unwrap();
        assert_eq!(choose("pc:a", &source, &root), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}

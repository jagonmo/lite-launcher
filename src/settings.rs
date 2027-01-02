//! Settings in `settings.json` (next to `games.json`). They are edited from the Settings screen
//! and saved immediately; they can also be edited by hand.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// Chosen language: the system's, or a fixed one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LangPref {
    Auto,
    Es,
    En,
}

impl LangPref {
    fn code(self) -> &'static str {
        match self {
            LangPref::Auto => "auto",
            LangPref::Es => "es",
            LangPref::En => "en",
        }
    }

    fn from_code(s: &str) -> Self {
        match s {
            "es" => LangPref::Es,
            "en" => LangPref::En,
            _ => LangPref::Auto,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Accent color (selection borders, buttons, feather).
    pub accent: (u8, u8, u8),
    /// Feather animation at startup.
    pub boot_animation: bool,
    /// Feather "heartbeat" sound.
    pub boot_sound: bool,
    /// A soft tick when moving around and changing values.
    pub nav_sounds: bool,
    /// Shows the Debug page in the quick panel.
    pub dev_mode: bool,
    /// 24-hour clock (otherwise 12-hour).
    pub clock_24h: bool,
    /// UI language.
    pub language: LangPref,
    /// Icons of the installed stores in the top bar.
    pub show_stores: bool,
    /// File from the `wallpapers` folder used as background ("" = focused game's art).
    pub wallpaper: String,
    /// The accent color is taken from the wallpaper.
    pub accent_sync: bool,
    /// Windows: close Steam when you come back from a Steam game, if LiteLauncher started it.
    pub close_steam: bool,
    /// Windows: close the desktop (Explorer and Game Bar) when starting full screen.
    pub console_on_start: bool,
    /// Closes unneeded programs at start and after each game, in console mode.
    pub auto_clean: bool,
    /// Windows: Unreal and Unity games are set to borderless before they start.
    pub borderless: bool,
    /// Windows: the game is paused while the quick panel is open over it.
    pub pause_game: bool,
    /// Windows: screen size and refresh rate while a game runs; `None` changes nothing.
    pub game_resolution: Option<(u32, u32)>,
    pub game_refresh: Option<u32>,
    /// ASUS performance mode to apply at start; `None` leaves the system's.
    pub performance: Option<crate::asus::Mode>,
    /// Favorite game ids in the user's order ("steam:620", "pc:<path>"…); the first is shown large.
    pub favorites: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            accent: (90, 170, 255),
            boot_animation: true,
            boot_sound: true,
            nav_sounds: true,
            dev_mode: false,
            clock_24h: true,
            language: LangPref::Auto,
            show_stores: true,
            wallpaper: String::new(),
            accent_sync: false,
            close_steam: true,
            console_on_start: true,
            auto_clean: true,
            borderless: true,
            pause_game: false,
            game_resolution: None,
            game_refresh: None,
            performance: None,
            favorites: Vec::new(),
        }
    }
}

fn to_json(s: &Settings) -> Value {
    json!({
        "accent": format!("#{:02X}{:02X}{:02X}", s.accent.0, s.accent.1, s.accent.2),
        "boot_animation": s.boot_animation,
        "boot_sound": s.boot_sound,
        "nav_sounds": s.nav_sounds,
        "dev_mode": s.dev_mode,
        "clock_24h": s.clock_24h,
        "language": s.language.code(),
        "show_stores": s.show_stores,
        "wallpaper": s.wallpaper,
        "accent_sync": s.accent_sync,
        "close_steam": s.close_steam,
        "console_mode": s.console_on_start,
        "auto_clean": s.auto_clean,
        "borderless": s.borderless,
        "pause_game": s.pause_game,
        "game_resolution": s.game_resolution.map(|(w, h)| format!("{w}x{h}")),
        "game_refresh": s.game_refresh,
        "performance": s.performance.map(crate::asus::Mode::name),
        "favorites": s.favorites,
    })
}

pub fn parse(text: &str) -> Settings {
    let d = Settings::default();
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return d;
    };
    let b = |k: &str, def: bool| v.get(k).and_then(Value::as_bool).unwrap_or(def);
    Settings {
        accent: v
            .get("accent")
            .and_then(Value::as_str)
            .and_then(crate::gfx::parse_hex)
            .unwrap_or(d.accent),
        boot_animation: b("boot_animation", d.boot_animation),
        boot_sound: b("boot_sound", d.boot_sound),
        nav_sounds: b("nav_sounds", d.nav_sounds),
        dev_mode: b("dev_mode", d.dev_mode),
        clock_24h: b("clock_24h", d.clock_24h),
        language: v
            .get("language")
            .and_then(Value::as_str)
            .map_or(d.language, LangPref::from_code),
        show_stores: b("show_stores", d.show_stores),
        wallpaper: v
            .get("wallpaper")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        accent_sync: b("accent_sync", d.accent_sync),
        close_steam: b("close_steam", d.close_steam),
        console_on_start: b("console_mode", d.console_on_start),
        auto_clean: b("auto_clean", d.auto_clean),
        borderless: b("borderless", d.borderless),
        pause_game: b("pause_game", d.pause_game),
        game_resolution: v
            .get("game_resolution")
            .and_then(Value::as_str)
            .and_then(|t| t.split_once('x'))
            .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))),
        performance: v
            .get("performance")
            .and_then(|x| x.as_str())
            .and_then(crate::asus::Mode::parse),
        game_refresh: v
            .get("game_refresh")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|&n| n > 0),
        favorites: v
            .get("favorites")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
    }
}

pub fn load_from(file: &Path) -> Settings {
    match fs::read_to_string(file) {
        Ok(t) => parse(&t),
        Err(_) => {
            let s = Settings::default();
            let _ = save_to(file, &s);
            s
        }
    }
}

/// Saves while keeping keys we do not know (in case a future version adds more).
pub fn save_to(path: &Path, s: &Settings) -> Result<(), String> {
    let mut root = fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    if let (Some(obj), Value::Object(new)) = (root.as_object_mut(), to_json(s)) {
        obj.extend(new);
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    fs::write(path, text + "\n").map_err(|e| e.to_string())
}

pub fn file() -> PathBuf {
    crate::platform::config_dir_in_use().join("settings.json")
}

pub fn load() -> Settings {
    load_from(&file())
}

pub fn save(s: &Settings) -> Result<(), String> {
    save_to(&file(), s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_and_fallbacks() {
        let s = parse(r##"{ "accent": "#46C878", "boot_sound": false, "language": "en" }"##);
        assert_eq!(s.accent, (70, 200, 120));
        assert!(!s.boot_sound);
        assert!(s.boot_animation);
        assert_eq!(s.language, LangPref::En);
        assert_eq!(parse("roto"), Settings::default());
        assert_eq!(
            parse(r#"{ "accent": "azul" }"#).accent,
            Settings::default().accent
        );
        assert_eq!(
            parse(r#"{ "language": "klingon" }"#).language,
            LangPref::Auto
        );
    }

    #[test]
    fn favorites_keep_order_and_skip_junk() {
        let s = parse(r#"{ "favorites": ["steam:620", 7, "pc:C:\\x.exe", "epic:Dove"] }"#);
        assert_eq!(s.favorites, ["steam:620", "pc:C:\\x.exe", "epic:Dove"]);
        assert!(parse(r#"{ "favorites": "steam:620" }"#)
            .favorites
            .is_empty());
        let back = parse(&to_json(&s).to_string());
        assert_eq!(back.favorites, s.favorites);
    }

    #[test]
    fn creates_default_file() {
        let dir = std::env::temp_dir().join(format!("ll_settings_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let f = dir.join("settings.json");
        assert_eq!(load_from(&f), Settings::default());
        assert!(fs::read_to_string(&f)
            .unwrap()
            .contains("\"accent\": \"#5AAAFF\""));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn saves_and_keeps_unknown_keys() {
        let dir = std::env::temp_dir().join(format!("ll_settings_save_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let f = dir.join("settings.json");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&f, r##"{ "futuro": 42, "accent": "#000000" }"##).unwrap();
        let s = Settings {
            accent: (255, 110, 170),
            language: LangPref::En,
            clock_24h: false,
            ..Settings::default()
        };
        save_to(&f, &s).unwrap();
        assert_eq!(load_from(&f), s);
        assert!(fs::read_to_string(&f).unwrap().contains("\"futuro\": 42"));
        let _ = fs::remove_dir_all(&dir);
    }
}

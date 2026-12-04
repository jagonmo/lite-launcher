//! Ajustes en `settings.json` (junto a `games.json`). Se editan desde la pantalla de Ajustes
//! y se guardan al momento; también se pueden editar a mano.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// Idioma elegido: el del sistema, o uno fijo.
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
    /// Color de acento (bordes de selección, botones, pluma).
    pub accent: (u8, u8, u8),
    /// Animación de la pluma al iniciar.
    pub boot_animation: bool,
    /// Sonido del "latido" de la pluma.
    pub boot_sound: bool,
    /// Hora en formato 24 h (si no, 12 h).
    pub clock_24h: bool,
    /// Idioma de la interfaz.
    pub language: LangPref,
    /// Íconos de las tiendas instaladas en la barra superior.
    pub show_stores: bool,
    /// Archivo de la carpeta `wallpapers` usado de fondo ("" = portada del juego enfocado).
    pub wallpaper: String,
    /// El color de acento se toma del fondo de pantalla.
    pub accent_sync: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            accent: (90, 170, 255),
            boot_animation: true,
            boot_sound: true,
            clock_24h: true,
            language: LangPref::Auto,
            show_stores: true,
            wallpaper: String::new(),
            accent_sync: false,
        }
    }
}

fn to_json(s: &Settings) -> Value {
    json!({
        "accent": format!("#{:02X}{:02X}{:02X}", s.accent.0, s.accent.1, s.accent.2),
        "boot_animation": s.boot_animation,
        "boot_sound": s.boot_sound,
        "clock_24h": s.clock_24h,
        "language": s.language.code(),
        "show_stores": s.show_stores,
        "wallpaper": s.wallpaper,
        "accent_sync": s.accent_sync,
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

/// Guarda conservando claves que no conocemos (por si una versión futura agrega más).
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
    fn valores_y_respaldos() {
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
    fn crea_archivo_por_defecto() {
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
    fn guarda_y_conserva_claves_ajenas() {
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

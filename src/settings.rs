//! Ajustes en `settings.json` (junto a `games.json`). Si no existe, se crea con los valores
//! por defecto para que sea fácil de editar. Las pantallas de Ajustes llegarán después.

use serde_json::{json, Value};
use std::fs;
use std::path::Path;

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
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            accent: (90, 170, 255),
            boot_animation: true,
            boot_sound: true,
            clock_24h: true,
        }
    }
}

fn to_json(s: &Settings) -> Value {
    json!({
        "accent": format!("#{:02X}{:02X}{:02X}", s.accent.0, s.accent.1, s.accent.2),
        "boot_animation": s.boot_animation,
        "boot_sound": s.boot_sound,
        "clock_24h": s.clock_24h,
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
    }
}

pub fn load_from(file: &Path) -> Settings {
    match fs::read_to_string(file) {
        Ok(t) => parse(&t),
        Err(_) => {
            let s = Settings::default();
            if let Some(dir) = file.parent() {
                let _ = fs::create_dir_all(dir);
            }
            if let Ok(t) = serde_json::to_string_pretty(&to_json(&s)) {
                let _ = fs::write(file, t + "\n");
            }
            s
        }
    }
}

pub fn load() -> Settings {
    load_from(&crate::platform::config_dir_in_use().join("settings.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valores_y_respaldos() {
        let s = parse(r##"{ "accent": "#46C878", "boot_sound": false }"##);
        assert_eq!(s.accent, (70, 200, 120));
        assert!(!s.boot_sound);
        assert!(s.boot_animation);
        assert_eq!(parse("roto"), Settings::default());
        assert_eq!(
            parse(r#"{ "accent": "azul" }"#).accent,
            Settings::default().accent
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
}

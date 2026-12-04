//! Juegos y apps agregados a mano en `games.json`.
//!
//! ```json
//! { "games": [
//!   { "name": "Moonlight", "path": "C:\\Program Files\\Moonlight Game Streaming\\Moonlight.exe" },
//!   { "name": "Cartridges", "path": "flatpak", "args": ["run", "page.kramo.Cartridges"], "platform": "App" },
//!   { "path": "D:\\Juegos\\MiJuego\\juego.exe", "workdir": "D:\\Juegos\\MiJuego" }
//! ] }
//! ```
//! `name` es opcional (se usa el nombre del archivo), igual que `args`, `workdir` y
//! `platform` (por defecto "PC"). Si `path` contiene `://` se trata como URI.

use super::{Art, Game, Launch};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_PLATFORM: &str = "PC";

/// Nombre legible a partir de una ruta: `C:\Juegos\Hollow Knight.exe` -> `Hollow Knight`.
pub fn name_from_path(path: &str) -> String {
    let p = Path::new(path);
    p.file_stem()
        .or_else(|| p.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.to_string())
}

fn entry_to_game(e: &Value) -> Option<Game> {
    let path = e
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let name = e
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| name_from_path(path));
    let platform = e
        .get("platform")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_PLATFORM)
        .to_string();
    let launch = if path.contains("://") {
        Launch::Uri(path.to_string())
    } else {
        // "args": ["--a", "b c"]  (recomendado)  o  "args": "--a --b"  (se separa por espacios)
        let args = match e.get("args") {
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect(),
            Some(Value::String(s)) => s.split_whitespace().map(String::from).collect(),
            _ => Vec::new(),
        };
        let workdir = e
            .get("workdir")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        Launch::Exec {
            program: path.to_string(),
            args,
            workdir,
        }
    };
    // Arte opcional: "cover", "hero", "logo" (rutas a imágenes JPG/PNG).
    let img = |k: &str| {
        e.get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    };
    let art = Art {
        cover: img("cover"),
        hero: img("hero"),
        logo: img("logo"),
    };
    let id = format!("pc:{launch}");
    Some(Game {
        id,
        name,
        platform,
        launch,
        art,
        last_played: 0,
    })
}

/// Acepta `{ "games": [...] }` o directamente `[...]`. Entradas inválidas se ignoran.
pub fn parse(json: &str) -> Vec<Game> {
    let Ok(v) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let list = match &v {
        Value::Array(a) => a,
        _ => match v.get("games").and_then(Value::as_array) {
            Some(a) => a,
            None => return Vec::new(),
        },
    };
    list.iter().filter_map(entry_to_game).collect()
}

/// Lee el archivo si existe; si no existe o está mal, no hay juegos manuales.
pub fn load(config: &Path) -> Vec<Game> {
    fs::read_to_string(config)
        .map(|t| parse(&t))
        .unwrap_or_default()
}

/// Agrega una entrada (sin duplicar rutas) y guarda. Devuelve el nombre agregado.
pub fn add(config: &Path, path: &str, name: Option<&str>) -> Result<String, String> {
    let path = path.trim();
    if path.is_empty() {
        return Err("ruta vacía".into());
    }
    let mut root: Value = match fs::read_to_string(config) {
        Ok(t) => serde_json::from_str(&t)
            .map_err(|e| format!("{} no es JSON válido: {e}", config.display()))?,
        Err(_) => json!({ "games": [] }),
    };
    if root.is_array() {
        root = json!({ "games": root });
    }
    let games = root
        .as_object_mut()
        .ok_or("formato inesperado")?
        .entry("games")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or("\"games\" debe ser una lista")?;

    let name = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| name_from_path(path));
    if games
        .iter()
        .any(|g| g.get("path").and_then(Value::as_str) == Some(path))
    {
        return Ok(name); // ya estaba
    }
    games.push(json!({ "name": name, "path": path }));

    if let Some(dir) = config.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    fs::write(config, text + "\n").map_err(|e| format!("{}: {e}", config.display()))?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entradas_variadas() {
        let g = parse(
            r#"{ "games": [
                { "name": "Moonlight", "path": "C:\\Apps\\Moonlight.exe" },
                { "name": "Cartridges", "path": "flatpak", "args": ["run", "page.kramo.Cartridges"], "platform": "App" },
                { "path": "/opt/juegos/Mi Juego.x86_64", "args": "--fullscreen --vsync", "workdir": "/opt/juegos" },
                { "name": "Steam BP", "path": "steam://open/bigpicture" },
                { "name": "sin ruta" },
                "basura"
            ] }"#,
        );
        assert_eq!(g.len(), 4);
        assert_eq!(g[0].platform, "PC");
        assert_eq!(
            g[1].launch,
            Launch::Exec {
                program: "flatpak".into(),
                args: vec!["run".into(), "page.kramo.Cartridges".into()],
                workdir: None
            }
        );
        assert_eq!(g[1].platform, "App");
        assert_eq!(g[2].name, "Mi Juego");
        assert_eq!(
            g[2].launch,
            Launch::Exec {
                program: "/opt/juegos/Mi Juego.x86_64".into(),
                args: vec!["--fullscreen".into(), "--vsync".into()],
                workdir: Some(PathBuf::from("/opt/juegos"))
            }
        );
        assert_eq!(g[3].launch, Launch::Uri("steam://open/bigpicture".into()));
    }

    #[test]
    fn lista_directa_y_json_invalido() {
        assert_eq!(parse(r#"[ { "path": "x.exe" } ]"#)[0].name, "x");
        assert!(parse("{ no es json").is_empty());
        assert!(parse(r#"{ "otra": 1 }"#).is_empty());
    }

    #[test]
    fn agregar_crea_archivo_y_no_duplica() {
        let dir = std::env::temp_dir().join(format!("ll_custom_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cfg = dir.join("sub").join("games.json");

        assert_eq!(add(&cfg, "/juegos/Celeste.exe", None).unwrap(), "Celeste");
        assert_eq!(
            add(&cfg, "/apps/moonlight", Some("Moonlight")).unwrap(),
            "Moonlight"
        );
        add(&cfg, "/juegos/Celeste.exe", None).unwrap(); // repetido
        let games = load(&cfg);
        assert_eq!(
            games.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
            vec!["Celeste", "Moonlight"]
        );

        fs::write(&cfg, "{ roto").unwrap();
        assert!(add(&cfg, "/x", None).is_err()); // no pisa un archivo que el usuario rompió
        let _ = fs::remove_dir_all(&dir);
    }
}

//! Lectura de bibliotecas instaladas directamente desde disco/registro,
//! sin abrir ningún launcher, más los juegos/apps que agregue el usuario.

pub mod custom;
pub mod epic;
pub mod steam;
pub mod vdf;

use std::fmt;
use std::path::PathBuf;

/// Cómo se abre un juego.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// URI con protocolo propio (p. ej. `steam://rungameid/620`).
    Uri(String),
    /// Ejecutable, acceso directo o comando en el PATH (p. ej. `flatpak`).
    Exec {
        program: String,
        args: Vec<String>,
        workdir: Option<PathBuf>,
    },
}

impl fmt::Display for Launch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Launch::Uri(u) => write!(f, "{u}"),
            Launch::Exec { program, args, .. } if args.is_empty() => write!(f, "{program}"),
            Launch::Exec { program, args, .. } => write!(f, "{program} {}", args.join(" ")),
        }
    }
}

/// Arte disponible en disco (lo que exista; lo que falte se dibuja con un respaldo).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Art {
    /// Portada vertical (600×900 en Steam).
    pub cover: Option<PathBuf>,
    /// Arte ancho de fondo (hero).
    pub hero: Option<PathBuf>,
    /// Logo del título con transparencia.
    pub logo: Option<PathBuf>,
}

/// Un juego (o app) sin importar la plataforma.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    /// Identificador estable: "steam:620", "epic:Dove", "pc:<ruta>".
    pub id: String,
    pub name: String,
    /// Etiqueta que se muestra: "Steam", "Epic", "PC", o la que el usuario ponga.
    pub platform: String,
    pub launch: Launch,
    pub art: Art,
    /// Última vez jugado (segundos Unix; 0 = nunca o desconocido).
    pub last_played: i64,
}

/// Todas las fuentes, ordenado por nombre. Las fechas de "jugado" combinan lo que reporta
/// la plataforma con lo que LiteLauncher registró al lanzar.
pub fn scan_all() -> Vec<Game> {
    let mut all = steam::scan(&crate::platform::steam_roots());
    all.extend(epic::scan());
    all.extend(custom::load(&crate::platform::config_file()));
    let played = crate::state::load_played();
    for g in &mut all {
        if let Some(t) = played.get(&g.id) {
            g.last_played = g.last_played.max(*t);
        }
    }
    all.sort_by_key(|g| g.name.to_lowercase());
    all
}

/// En Windows, un juego de Steam se lanza con `steam.exe -silent -applaunch <id>`: si Steam no
/// estaba abierto arranca solo en la bandeja, sin ventana ni Big Picture. `None` si no aplica.
#[cfg(windows)]
fn steam_silent(uri: &str) -> Option<bool> {
    let id = steam_appid(uri)?;
    let root = crate::platform::steam_roots().into_iter().next()?;
    let exe = root.join("steam.exe");
    if !exe.is_file() {
        return None;
    }
    let args = [
        "-silent".to_string(),
        "-applaunch".to_string(),
        id.to_string(),
    ];
    Some(crate::platform::run_program(
        &exe.to_string_lossy(),
        &args,
        Some(&root),
    ))
}

#[cfg(not(windows))]
fn steam_silent(_uri: &str) -> Option<bool> {
    None
}

/// `steam://rungameid/620` → `620` (solo appids numéricos de Steam).
#[cfg_attr(not(windows), allow(dead_code))]
fn steam_appid(uri: &str) -> Option<&str> {
    let id = uri.strip_prefix("steam://rungameid/")?;
    // Los accesos "no Steam" usan ids de 64 bits, que -applaunch no acepta.
    id.parse::<u32>().ok().map(|_| id)
}

pub fn launch(game: &Game) -> bool {
    let ok = match &game.launch {
        Launch::Uri(u) => steam_silent(u).unwrap_or_else(|| crate::platform::open_uri(u)),
        Launch::Exec {
            program,
            args,
            workdir,
        } => crate::platform::run_program(program, args, workdir.as_deref()),
    };
    if ok {
        crate::state::record_played(&game.id);
    }
    ok
}

#[cfg(test)]
mod launch_tests {
    #[test]
    fn appid_de_steam() {
        assert_eq!(super::steam_appid("steam://rungameid/620"), Some("620"));
        assert_eq!(super::steam_appid("steam://rungameid/"), None);
        assert_eq!(
            super::steam_appid("steam://rungameid/12345678901234567890x"),
            None
        );
        assert_eq!(super::steam_appid("com.epicgames.launcher://apps/x"), None);
    }
}

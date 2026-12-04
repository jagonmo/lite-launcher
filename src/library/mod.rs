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

/// Un juego (o app) sin importar la plataforma.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    pub name: String,
    /// Etiqueta que se muestra: "Steam", "Epic", "PC", o la que el usuario ponga.
    pub platform: String,
    pub launch: Launch,
}

/// Todas las fuentes, ordenado por nombre.
pub fn scan_all() -> Vec<Game> {
    let mut all = steam::scan(&crate::platform::steam_roots());
    all.extend(epic::scan());
    all.extend(custom::load(&crate::platform::config_file()));
    all.sort_by_key(|g| g.name.to_lowercase());
    all
}

pub fn launch(game: &Game) -> bool {
    match &game.launch {
        Launch::Uri(u) => crate::platform::open_uri(u),
        Launch::Exec {
            program,
            args,
            workdir,
        } => crate::platform::run_program(program, args, workdir.as_deref()),
    }
}

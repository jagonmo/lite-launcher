//! Lectura de bibliotecas instaladas directamente desde disco/registro,
//! sin abrir ningún launcher.

pub mod epic;
pub mod steam;
pub mod vdf;

/// Un juego instalado, sin importar la plataforma.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    pub name: String,
    pub platform: &'static str,
    /// URI que abre el juego (p. ej. `steam://rungameid/620`).
    pub launch: String,
}

/// Todas las plataformas, ordenado por nombre.
pub fn scan_all() -> Vec<Game> {
    let mut all = steam::scan(&crate::platform::steam_roots());
    all.extend(epic::scan());
    all.sort_by_key(|g| g.name.to_lowercase());
    all
}

pub fn launch(game: &Game) -> bool {
    crate::platform::open_uri(&game.launch)
}

//! Textos de la interfaz. Idioma del sistema si hay traducción; si no, inglés.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Es,
}

pub struct Strings {
    pub title: &'static str,
    pub game_one: &'static str,
    pub game_many: &'static str,
    pub empty: &'static str,
    pub play: &'static str,
    pub refresh: &'static str,
    pub launching: &'static str, // "{}" = nombre del juego
    pub failed: &'static str,
    pub added: &'static str,
    pub add_failed: &'static str,
}

const EN: Strings = Strings {
    title: "Library",
    game_one: "game",
    game_many: "games",
    empty: "No Steam or Epic games found",
    play: "Play",
    refresh: "Refresh",
    launching: "Launching {}…",
    failed: "Couldn't launch {}",
    added: "Added {}",
    add_failed: "Couldn't add {}",
};

const ES: Strings = Strings {
    title: "Biblioteca",
    game_one: "juego",
    game_many: "juegos",
    empty: "No se encontraron juegos de Steam ni Epic",
    play: "Jugar",
    refresh: "Actualizar",
    launching: "Iniciando {}…",
    failed: "No se pudo iniciar {}",
    added: "Agregado: {}",
    add_failed: "No se pudo agregar {}",
};

/// "es-MX", "es_ES.UTF-8", "es" -> Es; cualquier otro -> En.
pub fn from_locale(locale: Option<&str>) -> Lang {
    match locale.map(|l| l.to_ascii_lowercase()) {
        Some(l) if l == "es" || l.starts_with("es-") || l.starts_with("es_") => Lang::Es,
        _ => Lang::En,
    }
}

pub fn detect() -> Lang {
    // LITELAUNCHER_LANG permite forzarlo (útil para probar).
    let forced = std::env::var("LITELAUNCHER_LANG").ok();
    from_locale(forced.as_deref().or(sys_locale::get_locale().as_deref()))
}

pub fn strings(lang: Lang) -> &'static Strings {
    match lang {
        Lang::Es => &ES,
        Lang::En => &EN,
    }
}

pub fn fill(template: &str, value: &str) -> String {
    template.replacen("{}", value, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detecta_variantes_y_respaldo() {
        assert_eq!(from_locale(Some("es-MX")), Lang::Es);
        assert_eq!(from_locale(Some("es_AR.UTF-8")), Lang::Es);
        assert_eq!(from_locale(Some("ES")), Lang::Es);
        assert_eq!(from_locale(Some("en-US")), Lang::En);
        assert_eq!(from_locale(Some("sv-SE")), Lang::En); // sin traducción -> inglés
        assert_eq!(from_locale(Some("est")), Lang::En); // no confundir con "es"
        assert_eq!(from_locale(None), Lang::En);
    }
}

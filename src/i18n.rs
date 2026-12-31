//! UI strings. System language if there is a translation; otherwise English.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Es,
}

pub struct Strings {
    pub lang: Lang,
    pub home: &'static str,
    pub continue_playing: &'static str,
    pub featured: &'static str,
    pub empty: &'static str,
    pub play: &'static str,
    pub refresh: &'static str,
    pub launching: &'static str, // "{}" = game name
    pub failed: &'static str,
    pub added: &'static str,
    pub add_failed: &'static str,
    pub open: &'static str,
    pub close: &'static str,
    pub opening: &'static str, // "{}" = store
    pub closing: &'static str,
    pub stores: &'static str,
    pub wallpaper: &'static str,
    pub wall_image: &'static str,
    pub wall_none: &'static str,
    pub wall_sync: &'static str,
    pub wall_folder: &'static str,
    pub wall_hint: &'static str,
    pub animated: &'static str,
    pub close_steam: &'static str,
    pub favorites: &'static str,
    pub more_favorites: &'static str,
    pub recent: &'static str,
    pub options: &'static str,
    pub add_fav: &'static str,
    pub remove_fav: &'static str,
    pub arrange: &'static str,
    pub arrange_need: &'static str,
    pub arranging: &'static str,
    pub library: &'static str,
    pub add_game: &'static str,
    pub add_hint: &'static str,
    pub browse_title: &'static str,
    pub places: &'static str,
    pub up_folder: &'static str,
    pub add: &'static str,
    pub remove_lib: &'static str,
    pub removed: &'static str,
    pub empty_folder: &'static str,
    pub drop_hint: &'static str,
    pub place: &'static str,
    pub cancel: &'static str,
    pub quick_panel: &'static str,
    pub volume: &'static str,
    pub muted: &'static str,
    pub audio_output: &'static str,
    pub connecting: &'static str,
    pub connect_failed: &'static str,
    pub password: &'static str,
    pub need_location: &'static str,
    pub wifi_unavailable: &'static str,
    pub searching: &'static str,
    pub no_networks: &'static str,
    pub connected: &'static str,
    pub saved: &'static str,
    pub open_network: &'static str,
    pub secured: &'static str,
    pub ok: &'static str,
    pub keyboard_hint: &'static str,
    pub resolution: &'static str,
    pub fps_limit: &'static str,
    pub console_mode: &'static str,
    pub desktop_mode: &'static str,
    pub console_on_start: &'static str,
    pub power: &'static str,
    pub networks: &'static str,
    pub over_game: &'static str,
    pub behind_game: &'static str,
    pub over_exclusive: &'static str,
    pub in_front: &'static str,
    pub asus_buttons: &'static str,
    pub last_code: &'static str,
    pub tab_general: &'static str,
    pub tab_games: &'static str,
    pub tab_system: &'static str,
    pub performance: &'static str,
    pub silent: &'static str,
    pub balanced: &'static str,
    pub unchanged: &'static str,
    pub devices: &'static str,
    pub bt_pin: &'static str,
    pub bt_forget: &'static str,
    pub bt_failed: &'static str,
    pub bt_unavailable: &'static str,
    pub bt_none: &'static str,
    pub bt_paired: &'static str,
    pub bt_available: &'static str,
    pub no_limit: &'static str,
    pub not_available: &'static str,
    pub native: &'static str,
    pub processes: &'static str,
    pub save_reference: &'static str,
    pub reference: &'static str,
    pub no_reference: &'static str,
    pub brightness: &'static str,
    pub sleep: &'static str,
    pub restart: &'static str,
    pub shut_down: &'static str,
    pub press_again: &'static str,
    pub select: &'static str,
    pub settings: &'static str,
    pub appearance: &'static str,
    pub language: &'static str,
    pub about: &'static str,
    pub accent: &'static str,
    pub custom_hue: &'static str,
    pub boot_anim: &'static str,
    pub boot_sound: &'static str,
    pub clock: &'static str,
    pub lang_auto: &'static str,
    pub back: &'static str,
    pub change: &'static str,
    pub version: &'static str,
    pub config_folder: &'static str,
    pub about_text: &'static str,
}

const EN: Strings = Strings {
    lang: Lang::En,
    home: "Home",
    continue_playing: "CONTINUE PLAYING",
    featured: "FEATURED",
    empty: "No games found. Install some on Steam or Epic, or drag an .exe here.",
    play: "Play",
    refresh: "Refresh",
    launching: "Launching {}…",
    failed: "Couldn't launch {}",
    added: "Added {}",
    add_failed: "Couldn't add {}",
    open: "Open",
    close: "Close",
    opening: "Opening {}…",
    closing: "Closing {}…",
    stores: "Store shortcuts",
    wallpaper: "Wallpaper",
    wall_image: "Image",
    wall_none: "Game art",
    wall_sync: "Accent color from wallpaper",
    wall_folder: "Open wallpapers folder",
    wall_hint: "Copy PNG, JPG, GIF or WebP images here:",
    animated: "animated",
    close_steam: "Close Steam after playing",
    favorites: "Favorites",
    more_favorites: "More favorites",
    recent: "Recent",
    options: "Options",
    add_fav: "Add to favorites",
    remove_fav: "Remove from favorites",
    arrange: "Arrange favorites",
    arrange_need: "available with 2 or more",
    arranging: "Arranging favorites · the first one is shown large",
    library: "Library",
    add_game: "Add a game or app…",
    add_hint: "Pick an .exe, a shortcut or a script: it is saved in games.json.",
    browse_title: "Add a game or app",
    places: "Places",
    up_folder: "Up one folder",
    add: "Add",
    remove_lib: "Remove from LiteLauncher",
    removed: "Removed: {}",
    empty_folder: "No games or apps here",
    drop_hint: "You can also drag an .exe onto the window.",
    place: "Place",
    cancel: "Cancel",
    quick_panel: "Quick panel",
    volume: "Volume",
    muted: "Muted",
    audio_output: "Audio output",
    connecting: "Connecting…",
    connect_failed: "Could not connect. Check the password.",
    password: "Password (8 characters or more)",
    need_location: "Turn on Location in Windows settings to list networks.",
    wifi_unavailable: "Wi-Fi is not available.",
    searching: "Searching…",
    no_networks: "No networks found.",
    connected: "Connected",
    saved: "Saved",
    open_network: "Open",
    secured: "Secured",
    ok: "OK",
    keyboard_hint: "X deletes · Y shift · Start connects · B back",
    resolution: "Game resolution",
    fps_limit: "Game FPS limit",
    console_mode: "Back to console mode",
    desktop_mode: "Switch to desktop",
    console_on_start: "Console mode at start (no desktop)",
    power: "Power",
    native: "Native",
    networks: "Networks",
    over_game: "Menu over a game",
    behind_game: "stayed behind",
    over_exclusive: "in front (game minimized)",
    in_front: "in front",
    asus_buttons: "ASUS buttons",
    last_code: "last code",
    tab_general: "General",
    tab_games: "Games",
    tab_system: "System",
    performance: "Performance",
    silent: "Silent",
    balanced: "Balanced",
    unchanged: "Unchanged",
    devices: "Devices",
    bt_pin: "Type {} on the device",
    bt_forget: "Press again to forget this device",
    bt_failed: "Could not pair. Put the device in pairing mode and try again.",
    bt_unavailable: "Bluetooth is not available",
    bt_none: "No devices found",
    bt_paired: "Paired",
    bt_available: "Available",
    no_limit: "No limit",
    not_available: "Not available",
    processes: "processes",
    save_reference: "Save as reference",
    reference: "Reference",
    no_reference: "No reference saved yet",
    brightness: "Brightness",
    sleep: "Sleep",
    restart: "Restart",
    shut_down: "Shut down",
    press_again: "Press again to confirm",
    select: "Select",
    settings: "Settings",
    appearance: "Appearance",
    language: "Language",
    about: "About",
    accent: "Accent color",
    custom_hue: "Custom hue",
    boot_anim: "Startup animation",
    boot_sound: "Startup sound",
    clock: "Clock format",
    lang_auto: "Automatic (system language)",
    back: "Back",
    change: "Change",
    version: "Version",
    config_folder: "Configuration folder",
    about_text: "Lightweight full-screen launcher for playing with a controller.",
};

const ES: Strings = Strings {
    lang: Lang::Es,
    home: "Inicio",
    continue_playing: "CONTINUAR JUGANDO",
    featured: "DESTACADO",
    empty: "No se encontraron juegos. Instala alguno en Steam o Epic, o arrastra un .exe aquí.",
    play: "Jugar",
    refresh: "Actualizar",
    launching: "Iniciando {}…",
    failed: "No se pudo iniciar {}",
    added: "Agregado: {}",
    add_failed: "No se pudo agregar {}",
    open: "Abrir",
    close: "Cerrar",
    opening: "Abriendo {}…",
    closing: "Cerrando {}…",
    stores: "Accesos a tiendas",
    wallpaper: "Fondo de pantalla",
    wall_image: "Imagen",
    wall_none: "Portada del juego",
    wall_sync: "Color de acento según el fondo",
    wall_folder: "Abrir carpeta de fondos",
    wall_hint: "Copia aquí imágenes PNG, JPG, GIF o WebP:",
    animated: "animado",
    close_steam: "Cerrar Steam al terminar de jugar",
    favorites: "Favoritos",
    more_favorites: "Más favoritos",
    recent: "Recientes",
    options: "Opciones",
    add_fav: "Añadir a favoritos",
    remove_fav: "Quitar de favoritos",
    arrange: "Organizar favoritos",
    arrange_need: "disponible con 2 o más",
    arranging: "Organizando favoritos · el primero se muestra en grande",
    library: "Biblioteca",
    add_game: "Agregar juego o app…",
    add_hint: "Elige un .exe, un acceso directo o un script: se guarda en games.json.",
    browse_title: "Agregar juego o app",
    places: "Lugares",
    up_folder: "Subir una carpeta",
    add: "Agregar",
    remove_lib: "Quitar de LiteLauncher",
    removed: "Quitado: {}",
    empty_folder: "No hay juegos ni apps aquí",
    drop_hint: "También puedes arrastrar un .exe a la ventana.",
    place: "Colocar",
    cancel: "Cancelar",
    quick_panel: "Panel rápido",
    volume: "Volumen",
    muted: "Silencio",
    audio_output: "Salida de audio",
    connecting: "Conectando…",
    connect_failed: "No se pudo conectar. Revisa la contraseña.",
    password: "Contraseña (8 caracteres o más)",
    need_location: "Activa la Ubicación en la configuración de Windows para ver las redes.",
    wifi_unavailable: "Wi-Fi no disponible.",
    searching: "Buscando…",
    no_networks: "No se encontraron redes.",
    connected: "Conectada",
    saved: "Guardada",
    open_network: "Abierta",
    secured: "Segura",
    ok: "OK",
    keyboard_hint: "X borra · Y mayúsculas · Start conecta · B atrás",
    resolution: "Resolución en juegos",
    fps_limit: "Límite de FPS",
    console_mode: "Volver a modo consola",
    desktop_mode: "Modo escritorio",
    console_on_start: "Modo consola al iniciar (sin escritorio)",
    power: "Energía",
    native: "Nativa",
    networks: "Redes",
    over_game: "Menú sobre juego",
    behind_game: "quedó detrás",
    over_exclusive: "al frente (juego minimizado)",
    in_front: "al frente",
    asus_buttons: "Botones ASUS",
    last_code: "último código",
    tab_general: "General",
    tab_games: "Juego",
    tab_system: "Sistema",
    performance: "Rendimiento",
    silent: "Silencioso",
    balanced: "Equilibrado",
    unchanged: "Sin cambios",
    devices: "Dispositivos",
    bt_pin: "Escribe {} en el dispositivo",
    bt_forget: "Presiona otra vez para olvidar el dispositivo",
    bt_failed:
        "No se pudo emparejar. Pon el dispositivo en modo de emparejamiento e inténtalo de nuevo.",
    bt_unavailable: "Bluetooth no está disponible",
    bt_none: "No se encontraron dispositivos",
    bt_paired: "Emparejado",
    bt_available: "Disponible",
    no_limit: "Sin límite",
    not_available: "No disponible",
    processes: "procesos",
    save_reference: "Guardar como referencia",
    reference: "Referencia",
    no_reference: "Aún no hay referencia",
    brightness: "Brillo",
    sleep: "Suspender",
    restart: "Reiniciar",
    shut_down: "Apagar",
    press_again: "Presiona otra vez",
    select: "Elegir",
    settings: "Ajustes",
    appearance: "Apariencia",
    language: "Idioma",
    about: "Acerca de",
    accent: "Color de acento",
    custom_hue: "Tono personalizado",
    boot_anim: "Animación de inicio",
    boot_sound: "Sonido de inicio",
    clock: "Formato de hora",
    lang_auto: "Automático (idioma del sistema)",
    back: "Volver",
    change: "Cambiar",
    version: "Versión",
    config_folder: "Carpeta de configuración",
    about_text: "Launcher ligero a pantalla completa para jugar con control.",
};

/// "es-MX", "es_ES.UTF-8", "es" -> Es; anything else -> En.
pub fn from_locale(locale: Option<&str>) -> Lang {
    match locale.map(|l| l.to_ascii_lowercase()) {
        Some(l) if l == "es" || l.starts_with("es-") || l.starts_with("es_") => Lang::Es,
        _ => Lang::En,
    }
}

pub fn detect() -> Lang {
    // LITELAUNCHER_LANG forces it (useful for testing).
    let forced = std::env::var("LITELAUNCHER_LANG").ok();
    from_locale(forced.as_deref().or(sys_locale::get_locale().as_deref()))
}

/// Final language according to the preference saved in Settings.
pub fn resolve(pref: crate::settings::LangPref) -> Lang {
    use crate::settings::LangPref;
    match pref {
        LangPref::Auto => detect(),
        LangPref::Es => Lang::Es,
        LangPref::En => Lang::En,
    }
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

/// "hace 2 h" / "2 h ago" from the elapsed seconds.
pub fn ago(lang: Lang, secs: i64) -> String {
    let m = secs.max(0) / 60;
    let h = m / 60;
    let d = h / 24;
    let pl = |n: i64, one: &str, many: &str| {
        if n == 1 {
            one.to_string()
        } else {
            many.to_string()
        }
    };
    match lang {
        Lang::Es => match () {
            _ if m < 1 => "hace un momento".into(),
            _ if h < 1 => format!("hace {m} min"),
            _ if d < 1 => format!("hace {h} h"),
            _ if d < 2 => "ayer".into(),
            _ if d < 7 => format!("hace {d} días"),
            _ if d < 30 => format!("hace {} {}", d / 7, pl(d / 7, "semana", "semanas")),
            _ if d < 365 => format!("hace {} {}", d / 30, pl(d / 30, "mes", "meses")),
            _ => "hace más de un año".into(),
        },
        Lang::En => match () {
            _ if m < 1 => "just now".into(),
            _ if h < 1 => format!("{m} min ago"),
            _ if d < 1 => format!("{h} h ago"),
            _ if d < 2 => "yesterday".into(),
            _ if d < 7 => format!("{d} days ago"),
            _ if d < 30 => format!("{} {} ago", d / 7, pl(d / 7, "week", "weeks")),
            _ if d < 365 => format!("{} {} ago", d / 30, pl(d / 30, "month", "months")),
            _ => "over a year ago".into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_variants_and_fallback() {
        assert_eq!(from_locale(Some("es-MX")), Lang::Es);
        assert_eq!(from_locale(Some("es_AR.UTF-8")), Lang::Es);
        assert_eq!(from_locale(Some("ES")), Lang::Es);
        assert_eq!(from_locale(Some("en-US")), Lang::En);
        assert_eq!(from_locale(Some("sv-SE")), Lang::En); // no translation -> English
        assert_eq!(from_locale(Some("est")), Lang::En); // no confundir con "es"
        assert_eq!(from_locale(None), Lang::En);
    }

    #[test]
    fn relative_time() {
        let (min, hour, day) = (60, 3600, 86400);
        assert_eq!(ago(Lang::Es, 30), "hace un momento");
        assert_eq!(ago(Lang::Es, 5 * min), "hace 5 min");
        assert_eq!(ago(Lang::Es, 2 * hour), "hace 2 h");
        assert_eq!(ago(Lang::Es, day + hour), "ayer");
        assert_eq!(ago(Lang::Es, 3 * day), "hace 3 días");
        assert_eq!(ago(Lang::Es, 7 * day), "hace 1 semana");
        assert_eq!(ago(Lang::Es, 40 * day), "hace 1 mes");
        assert_eq!(ago(Lang::Es, 90 * day), "hace 3 meses");
        assert_eq!(ago(Lang::En, 2 * hour), "2 h ago");
        assert_eq!(ago(Lang::En, 15 * day), "2 weeks ago");
        assert_eq!(ago(Lang::En, 400 * day), "over a year ago");
    }
}

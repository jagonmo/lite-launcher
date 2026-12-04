//! Todo lo que depende del sistema operativo vive aquí.

use std::path::{Path, PathBuf};
use std::process::Command;

// ------------------------------------------------------------------ Steam

#[cfg(windows)]
pub fn steam_roots() -> Vec<PathBuf> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let from_registry = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam")
        .and_then(|k| k.get_value::<String, _>("SteamPath"))
        .ok()
        .map(PathBuf::from);
    let fallback = PathBuf::from(r"C:\Program Files (x86)\Steam");
    from_registry
        .into_iter()
        .chain([fallback])
        .filter(|p| p.is_dir())
        .take(1)
        .collect()
}

#[cfg(not(windows))]
pub fn steam_roots() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    let candidates = [
        home.join(".steam/steam"),
        home.join(".local/share/Steam"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"), // Flatpak
    ];
    // ~/.steam/steam suele ser un enlace a ~/.local/share/Steam: deduplicar por ruta real.
    let mut seen = std::collections::HashSet::new();
    candidates
        .into_iter()
        .filter(|p| p.join("steamapps").is_dir())
        .filter(|p| seen.insert(std::fs::canonicalize(p).unwrap_or_else(|_| p.clone())))
        .collect()
}

// ------------------------------------------------------------ ejecutar cosas

/// Lanza un proceso sin esperarlo; un hilo lo recoge al terminar para no dejar zombis.
fn spawn_detached(mut cmd: Command) -> std::io::Result<()> {
    let mut child = cmd.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Carpeta de trabajo: la indicada, o la del propio ejecutable si es una ruta.
fn workdir_for(program: &str, workdir: Option<&Path>) -> Option<PathBuf> {
    if let Some(d) = workdir {
        return Some(d.to_path_buf());
    }
    let p = Path::new(program);
    if p.is_absolute() {
        p.parent().map(Path::to_path_buf)
    } else {
        None // comando del PATH (p. ej. "flatpak"): carpeta actual
    }
}

/// Abre un URI (steam://, com.epicgames.launcher://) con el programa asociado, sin mostrar consola.
pub fn open_uri(uri: &str) -> bool {
    spawn_detached(uri_command(uri)).is_ok()
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
fn uri_command(uri: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut c = Command::new("rundll32");
    c.args(["url.dll,FileProtocolHandler", uri])
        .creation_flags(CREATE_NO_WINDOW);
    c
}

#[cfg(not(windows))]
fn uri_command(uri: &str) -> Command {
    let mut c = Command::new("xdg-open");
    c.arg(uri);
    c
}

/// Ejecuta un programa, acceso directo o comando agregado por el usuario.
#[cfg(windows)]
pub fn run_program(program: &str, args: &[String], workdir: Option<&Path>) -> bool {
    use std::os::windows::process::CommandExt;
    const ERROR_ELEVATION_REQUIRED: i32 = 740;
    let dir = workdir_for(program, workdir);
    let ext = Path::new(program)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    let via_shell = matches!(ext.as_deref(), Some("lnk" | "url" | "bat" | "cmd"));

    if !via_shell {
        let mut c = Command::new(program);
        c.args(args);
        if let Some(d) = &dir {
            c.current_dir(d);
        }
        match spawn_detached(c) {
            Ok(()) => return true,
            // Pide administrador: abrirlo por el shell para que Windows muestre el aviso de UAC.
            Err(e) if e.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED) => {}
            Err(_) => return false,
        }
    }
    // `start` usa ShellExecute: abre accesos directos, .bat y programas que piden administrador.
    let mut c = Command::new("cmd");
    c.args(["/C", "start", ""])
        .arg(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW);
    if let Some(d) = &dir {
        c.current_dir(d);
    }
    spawn_detached(c).is_ok()
}

/// Ejecuta un programa, AppImage, script o comando del PATH agregado por el usuario.
#[cfg(not(windows))]
pub fn run_program(program: &str, args: &[String], workdir: Option<&Path>) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let p = Path::new(program);
    let not_executable = p.is_file()
        && p.metadata()
            .map(|m| m.permissions().mode() & 0o111 == 0)
            .unwrap_or(false);
    if not_executable {
        // Un archivo sin permiso de ejecución: abrirlo con la app asociada.
        let mut c = Command::new("xdg-open");
        c.arg(program);
        return spawn_detached(c).is_ok();
    }
    let mut c = Command::new(program);
    c.args(args);
    if let Some(d) = workdir_for(program, workdir) {
        c.current_dir(d);
    }
    spawn_detached(c).is_ok()
}

// --------------------------------------------------------------- Modo Juego

/// Si corremos dentro del Modo Juego de SteamOS (o cualquier sesión de gamescope, como la de
/// Bazzite o ChimeraOS). Ahí Steam es la interfaz del sistema: cerrarlo termina la sesión.
/// `LITELAUNCHER_GAMEMODE=1` / `=0` lo fuerza (útil para probar).
#[cfg_attr(windows, allow(dead_code))] // en Windows no hay Modo Juego
pub fn game_mode() -> bool {
    game_mode_from(|k| std::env::var(k).ok())
}

/// `game_mode` a partir de una función que lee variables de entorno (para las pruebas).
#[cfg_attr(windows, allow(dead_code))]
pub fn game_mode_from(var: impl Fn(&str) -> Option<String>) -> bool {
    match var("LITELAUNCHER_GAMEMODE").as_deref().map(str::trim) {
        Some("1" | "true" | "yes") => return true,
        Some("0" | "false" | "no") => return false,
        _ => {}
    }
    let desktop_is_gamescope = var("XDG_CURRENT_DESKTOP").is_some_and(|d| {
        d.split(':')
            .any(|p| p.trim().eq_ignore_ascii_case("gamescope"))
    });
    let gamescope_display = var("GAMESCOPE_WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty());
    desktop_is_gamescope || gamescope_display
}

// ----------------------------------------------------------- configuración

/// `games.json`: junto al ejecutable si ya existe ahí (modo portátil); si no, en la carpeta
/// de configuración del usuario. `LITELAUNCHER_CONFIG` permite indicar otra ruta.
pub fn config_file() -> PathBuf {
    if let Some(p) = std::env::var_os("LITELAUNCHER_CONFIG") {
        return PathBuf::from(p);
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        let p = dir.join("games.json");
        if p.is_file() {
            return p;
        }
    }
    config_dir().join("games.json")
}

/// Carpeta donde viven games.json, settings.json y state.json.
pub fn config_dir_in_use() -> PathBuf {
    config_file()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(config_dir)
}

#[cfg(windows)]
fn config_dir() -> PathBuf {
    // %APPDATA%\LiteLauncher
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("LiteLauncher")
}

#[cfg(not(windows))]
fn config_dir() -> PathBuf {
    // $XDG_CONFIG_HOME/litelauncher  (normalmente ~/.config/litelauncher)
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("litelauncher")
}

// ----------------------------------------------------------------- fuentes

/// Rutas candidatas de fuentes del sistema (la variable LITELAUNCHER_FONT tiene prioridad).
pub fn font_candidates(bold: bool) -> Vec<PathBuf> {
    let mut v = Vec::new();
    let var = if bold {
        "LITELAUNCHER_FONT_BOLD"
    } else {
        "LITELAUNCHER_FONT"
    };
    if let Some(p) = std::env::var_os(var) {
        v.push(PathBuf::from(p));
    }
    #[cfg(windows)]
    {
        let win = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let fonts = win.join("Fonts");
        let names: &[&str] = if bold {
            &["segoeuib.ttf", "arialbd.ttf"]
        } else {
            &["segoeui.ttf", "arial.ttf"]
        };
        v.extend(names.iter().map(|n| fonts.join(n)));
    }
    #[cfg(not(windows))]
    {
        let names: &[&str] = if bold {
            &[
                "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
                "/usr/share/fonts/noto/NotoSans-Bold.ttf",
                "/usr/share/fonts/google-noto/NotoSans-Bold.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
                "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
                "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
                "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf",
            ]
        } else {
            &[
                "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/TTF/DejaVuSans.ttf",
                "/usr/share/fonts/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
            ]
        };
        v.extend(names.iter().map(PathBuf::from));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn detecta_modo_juego() {
        assert!(!game_mode_from(env(&[])));
        assert!(!game_mode_from(env(&[("XDG_CURRENT_DESKTOP", "KDE")])));
        assert!(game_mode_from(env(&[("XDG_CURRENT_DESKTOP", "gamescope")])));
        assert!(game_mode_from(env(&[(
            "XDG_CURRENT_DESKTOP",
            "Gamescope:KDE"
        )])));
        assert!(game_mode_from(env(&[(
            "GAMESCOPE_WAYLAND_DISPLAY",
            "gamescope-0"
        )])));
        assert!(!game_mode_from(env(&[("GAMESCOPE_WAYLAND_DISPLAY", "")])));
    }

    #[test]
    fn modo_juego_forzado() {
        let gs = ("XDG_CURRENT_DESKTOP", "gamescope");
        assert!(!game_mode_from(env(&[gs, ("LITELAUNCHER_GAMEMODE", "0")])));
        assert!(game_mode_from(env(&[("LITELAUNCHER_GAMEMODE", "1")])));
        assert!(game_mode_from(env(&[
            gs,
            ("LITELAUNCHER_GAMEMODE", "otro")
        ])));
    }
}

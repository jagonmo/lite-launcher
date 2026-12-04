//! Todo lo que depende del sistema operativo vive aquí.

use std::path::PathBuf;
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

// --------------------------------------------------------------- abrir URI

/// Abre un URI (steam://, com.epicgames.launcher://) con el programa asociado, sin mostrar consola.
pub fn open_uri(uri: &str) -> bool {
    let mut cmd = uri_command(uri);
    match cmd.spawn() {
        Ok(mut child) => {
            // Recoger el proceso cuando termine para no dejar zombis.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(_) => false,
    }
}

#[cfg(windows)]
fn uri_command(uri: &str) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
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

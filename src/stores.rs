//! Accesos directos a las tiendas instaladas (Steam, Epic, Xbox): abrirlas para descargar
//! juegos y cerrarlas al terminar.

use crate::platform;
use image::RgbaImage;
use std::path::PathBuf;

#[derive(Clone, Debug)]
enum Open {
    Uri(&'static str),
    /// App de la Microsoft Store (AUMID), abierta con `explorer shell:AppsFolder\…`.
    #[cfg_attr(not(windows), allow(dead_code))]
    Package(&'static str),
}

#[derive(Clone, Debug)]
enum Close {
    /// La tienda se cierra sola con este URI (Steam termina sus descargas limpiamente).
    Uri(&'static str),
    /// Terminar sus procesos.
    #[cfg_attr(not(windows), allow(dead_code))]
    Kill,
}

#[derive(Clone, Debug)]
pub struct Store {
    pub id: &'static str,
    pub name: &'static str,
    /// Programa del que sacar el ícono.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub exe: Option<PathBuf>,
    open: Open,
    close: Close,
    /// Procesos; el primero indica si la tienda está abierta.
    procs: &'static [&'static str],
}

impl Store {
    pub fn initial(&self) -> String {
        self.name.chars().next().unwrap_or('?').to_string()
    }
}

/// Tiendas instaladas en este equipo.
#[cfg(windows)]
pub fn detect() -> Vec<Store> {
    let mut v = Vec::new();
    if let Some(root) = platform::steam_roots().into_iter().next() {
        let exe = root.join("steam.exe");
        v.push(Store {
            id: "steam",
            name: "Steam",
            exe: exe.is_file().then_some(exe),
            // Big Picture: tienda y descargas manejables con el control.
            open: Open::Uri("steam://open/bigpicture"),
            close: Close::Uri("steam://exit"),
            procs: &["steam.exe", "steamwebhelper.exe"],
        });
    }
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let epic_exe = ["ProgramFiles(x86)", "ProgramFiles"]
        .iter()
        .filter_map(|k| env(k))
        .flat_map(|p| {
            ["Win64", "Win32"].map(|b| {
                p.join(r"Epic Games\Launcher\Portal\Binaries")
                    .join(b)
                    .join("EpicGamesLauncher.exe")
            })
        })
        .find(|p| p.is_file());
    let epic_data = env("ProgramData")
        .map(|p| p.join(r"Epic\EpicGamesLauncher"))
        .is_some_and(|p| p.is_dir());
    if epic_exe.is_some() || epic_data {
        v.push(Store {
            id: "epic",
            name: "Epic Games",
            exe: epic_exe,
            open: Open::Uri("com.epicgames.launcher://store"),
            close: Close::Kill,
            procs: &["EpicGamesLauncher.exe", "EpicWebHelper.exe"],
        });
    }
    let xbox = env("LOCALAPPDATA")
        .map(|p| p.join(r"Packages\Microsoft.GamingApp_8wekyb3d8bbwe"))
        .is_some_and(|p| p.is_dir());
    if xbox {
        v.push(Store {
            id: "xbox",
            name: "Xbox",
            exe: None,
            open: Open::Package("Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App"),
            close: Close::Kill,
            procs: &["XboxPcApp.exe"],
        });
    }
    v
}

/// En Linux solo Steam (Epic y otras se usan desde Heroic, que se agrega a mano).
/// En el Modo Juego de SteamOS no hay tiendas: Steam ya es la pantalla de inicio, Big Picture no
/// aplica y `steam://exit` cerraría la sesión entera.
#[cfg(not(windows))]
pub fn detect() -> Vec<Store> {
    if platform::game_mode() || platform::steam_roots().is_empty() {
        return Vec::new();
    }
    vec![Store {
        id: "steam",
        name: "Steam",
        exe: None,
        open: Open::Uri("steam://open/bigpicture"),
        close: Close::Uri("steam://exit"),
        procs: &["steam"],
    }]
}

pub fn open(s: &Store) -> bool {
    match s.open {
        Open::Uri(u) => platform::open_uri(u),
        Open::Package(aumid) => platform::run_program(
            "explorer.exe",
            &[format!(r"shell:AppsFolder\{aumid}")],
            None,
        ),
    }
}

pub fn close(s: &Store) -> bool {
    match s.close {
        Close::Uri(u) => platform::open_uri(u),
        Close::Kill => kill(s.procs),
    }
}

#[cfg(windows)]
fn kill(procs: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new("taskkill");
    c.args(["/F", "/T"]);
    for p in procs {
        c.args(["/IM", p]);
    }
    c.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(not(windows))]
fn kill(procs: &[&str]) -> bool {
    // Intentar con todos aunque alguno falle.
    let ok: Vec<bool> = procs
        .iter()
        .map(|p| {
            std::process::Command::new("pkill")
                .args(["-x", p])
                .status()
                .is_ok_and(|s| s.success())
        })
        .collect();
    ok.contains(&true)
}

/// Para cada tienda, si está abierta ahora (una sola consulta de procesos).
pub fn running(stores: &[Store]) -> Vec<bool> {
    let names = process_names();
    stores
        .iter()
        .map(|s| {
            s.procs
                .first()
                .is_some_and(|p| names.iter().any(|n| n.eq_ignore_ascii_case(p)))
        })
        .collect()
}

#[cfg(windows)]
fn process_names() -> Vec<String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("tasklist")
        .args(["/FO", "CSV", "/NH"])
        .creation_flags(0x0800_0000)
        .output();
    match out {
        Ok(o) => parse_tasklist(&String::from_utf8_lossy(&o.stdout)),
        Err(_) => Vec::new(),
    }
}

/// `"steam.exe","1234","Console","1","45,000 K"` → nombres de imagen.
#[cfg_attr(not(windows), allow(dead_code))]
fn parse_tasklist(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.strip_prefix('"')?.split('"').next())
        .map(str::to_owned)
        .collect()
}

#[cfg(not(windows))]
fn process_names() -> Vec<String> {
    let Ok(rd) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    rd.flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .bytes()
                .all(|b| b.is_ascii_digit())
        })
        .filter_map(|e| std::fs::read_to_string(e.path().join("comm")).ok())
        .map(|s| s.trim().to_owned())
        .collect()
}

/// Ícono de la tienda tal como está instalado (no se incluyen logotipos en el programa).
pub fn icon(s: &Store) -> Option<RgbaImage> {
    #[cfg(windows)]
    {
        s.exe.as_deref().and_then(|p| win_icon::extract(p, 128))
    }
    #[cfg(not(windows))]
    {
        let names: &[&str] = match s.id {
            "steam" => &["steam", "com.valvesoftware.Steam"],
            _ => &[],
        };
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let mut bases = vec![
            PathBuf::from("/usr/share/icons/hicolor"),
            PathBuf::from("/var/lib/flatpak/exports/share/icons/hicolor"),
        ];
        if let Some(h) = home {
            bases.push(h.join(".local/share/icons/hicolor"));
            bases.push(h.join(".local/share/flatpak/exports/share/icons/hicolor"));
        }
        for size in ["256x256", "128x128", "96x96", "64x64", "48x48"] {
            for b in &bases {
                for n in names {
                    let p = b.join(size).join("apps").join(format!("{n}.png"));
                    if let Ok(img) = image::open(&p) {
                        return Some(img.to_rgba8());
                    }
                }
            }
        }
        None
    }
}

#[cfg(windows)]
mod win_icon {
    use image::RgbaImage;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows_sys::Win32::Graphics::Gdi::{
        DeleteObject, GetDC, GetDIBits, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        DIB_RGB_COLORS,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, GetIconInfo, PrivateExtractIconsW, HICON, ICONINFO,
    };

    /// Primer ícono de un .exe al tamaño pedido, en RGBA.
    pub fn extract(exe: &Path, size: i32) -> Option<RgbaImage> {
        let wide: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: búferes del tamaño indicado; los objetos GDI se liberan antes de salir.
        unsafe {
            let mut icon: HICON = std::ptr::null_mut();
            let mut id = 0u32;
            let n = PrivateExtractIconsW(wide.as_ptr(), 0, size, size, &mut icon, &mut id, 1, 0);
            if n == 0 || n == u32::MAX || icon.is_null() {
                return None;
            }
            let mut info: ICONINFO = std::mem::zeroed();
            let ok = GetIconInfo(icon, &mut info) != 0;
            let mut out = None;
            if ok && !info.hbmColor.is_null() {
                let mut bi: BITMAPINFO = std::mem::zeroed();
                bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bi.bmiHeader.biWidth = size;
                bi.bmiHeader.biHeight = -size; // de arriba hacia abajo
                bi.bmiHeader.biPlanes = 1;
                bi.bmiHeader.biBitCount = 32;
                bi.bmiHeader.biCompression = BI_RGB;
                let mut px = vec![0u8; (size * size * 4) as usize];
                let dc = GetDC(std::ptr::null_mut());
                let lines = GetDIBits(
                    dc,
                    info.hbmColor,
                    0,
                    size as u32,
                    px.as_mut_ptr().cast(),
                    &mut bi,
                    DIB_RGB_COLORS,
                );
                ReleaseDC(std::ptr::null_mut(), dc);
                if lines == size {
                    // BGRA → RGBA; íconos antiguos sin alfa: opacos.
                    let no_alpha = px.chunks(4).all(|c| c[3] == 0);
                    for c in px.chunks_mut(4) {
                        c.swap(0, 2);
                        if no_alpha {
                            c[3] = 255;
                        }
                    }
                    out = RgbaImage::from_raw(size as u32, size as u32, px);
                }
            }
            if ok {
                if !info.hbmColor.is_null() {
                    DeleteObject(info.hbmColor);
                }
                if !info.hbmMask.is_null() {
                    DeleteObject(info.hbmMask);
                }
            }
            DestroyIcon(icon);
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lista_de_procesos() {
        let t = "\"System Idle Process\",\"0\",\"Services\",\"0\",\"8 K\"\r\n\
                 \"steam.exe\",\"4120\",\"Console\",\"1\",\"52,412 K\"\r\n\
                 INFO: No tasks are running\r\n";
        assert_eq!(parse_tasklist(t), ["System Idle Process", "steam.exe"]);
    }
}

//! Shortcuts to the installed stores (Steam, Epic, Xbox, GOG Galaxy, EA app, Ubisoft Connect,
//! GeForce NOW, Battle.net, Amazon Games): open them to download
//! games and close them when done.

use crate::platform;
use image::RgbaImage;
use std::path::PathBuf;

#[derive(Clone, Debug)]
enum Open {
    Uri(&'static str),
    /// Microsoft Store app (AUMID), opened with `explorer shell:AppsFolder\…`.
    #[cfg_attr(not(windows), allow(dead_code))]
    Package(&'static str),
    /// Run the store's own program (`Store::exe`).
    #[cfg_attr(not(windows), allow(dead_code))]
    Exe,
}

#[derive(Clone, Debug)]
enum Close {
    /// The store closes itself with this URI (Steam finishes its downloads cleanly).
    Uri(&'static str),
    /// Kill its processes.
    #[cfg_attr(not(windows), allow(dead_code))]
    Kill,
}

#[derive(Clone, Debug)]
pub struct Store {
    pub id: &'static str,
    pub name: &'static str,
    /// Program to take the icon from.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub exe: Option<PathBuf>,
    open: Open,
    close: Close,
    /// Processes; the first one tells whether the store is running.
    procs: &'static [&'static str],
}

impl Store {
    pub fn initial(&self) -> String {
        self.name.chars().next().unwrap_or('?').to_string()
    }
}

/// The id of the store that a game's `platform` comes from.
pub fn of_platform(platform: &str) -> Option<&'static str> {
    Some(match platform {
        "Steam" => "steam",
        "Epic" => "epic",
        "Xbox" => "xbox",
        "GOG" => "gog",
        "EA" => "ea",
        "Ubisoft" => "ubisoft",
        "Amazon" => "amazon",
        "GeForce NOW" => "gfn",
        _ => return None,
    })
}

/// A store that is just a program: id, name, candidate paths, processes.
#[cfg(windows)]
type SimpleStore = (
    &'static str,
    &'static str,
    Vec<Option<PathBuf>>,
    &'static [&'static str],
);

/// Stores installed on this machine.
#[cfg(windows)]
pub fn detect() -> Vec<Store> {
    let mut v = Vec::new();
    if let Some(root) = platform::steam_roots().into_iter().next() {
        let exe = root.join("steam.exe");
        v.push(Store {
            id: "steam",
            name: "Steam",
            exe: exe.is_file().then_some(exe),
            // Big Picture: store and downloads usable with the controller.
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
        // The newer launcher installs per user.
        .chain(env("LOCALAPPDATA").map(|p| p.join(r"Epic Games\Launcher\EpicGamesLauncher.exe")))
        .find(|p| p.is_file());
    let epic_data = [
        env("ProgramData").map(|p| p.join(r"Epic\EpicGamesLauncher")),
        env("LOCALAPPDATA").map(|p| p.join("com.epicgames.eglv2")),
    ]
    .into_iter()
    .flatten()
    .any(|p| p.is_dir());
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
    let pf86 = env("ProgramFiles(x86)");
    let pf = env("ProgramFiles");
    let local = env("LOCALAPPDATA");
    let under = |base: &Option<PathBuf>, rel: &str| base.as_ref().map(|b| b.join(rel));
    let simple: [SimpleStore; 6] = [
        (
            "gog",
            "GOG Galaxy",
            vec![
                under(&pf86, r"GOG Galaxy\GalaxyClient.exe"),
                under(&pf, r"GOG Galaxy\GalaxyClient.exe"),
            ],
            &[
                "GalaxyClient.exe",
                "GalaxyClientService.exe",
                "GOG Galaxy Notifications Renderer.exe",
            ],
        ),
        (
            "ea",
            "EA app",
            vec![under(
                &pf,
                r"Electronic Arts\EA Desktop\EA Desktop\EADesktop.exe",
            )],
            &[
                "EADesktop.exe",
                "EABackgroundService.exe",
                "EALocalHostSvc.exe",
            ],
        ),
        (
            "ubisoft",
            "Ubisoft Connect",
            vec![
                under(&pf86, r"Ubisoft\Ubisoft Game Launcher\UbisoftConnect.exe"),
                under(&pf86, r"Ubisoft\Ubisoft Game Launcher\upc.exe"),
            ],
            &["UbisoftConnect.exe", "upc.exe", "UplayWebCore.exe"],
        ),
        (
            "gfn",
            "GeForce NOW",
            vec![under(
                &local,
                r"NVIDIA Corporation\GeForceNOW\CEF\GeForceNOW.exe",
            )],
            &["GeForceNOW.exe"],
        ),
        (
            "battlenet",
            "Battle.net",
            vec![under(&pf86, r"Battle.net\Battle.net.exe")],
            &["Battle.net.exe"],
        ),
        (
            "amazon",
            "Amazon Games",
            vec![under(&local, r"Amazon Games\App\Amazon Games.exe")],
            &["Amazon Games.exe"],
        ),
    ];
    for (id, name, paths, procs) in simple {
        if let Some(exe) = paths.into_iter().flatten().find(|p| p.is_file()) {
            v.push(Store {
                id,
                name,
                exe: Some(exe),
                open: Open::Exe,
                close: Close::Kill,
                procs,
            });
        }
    }
    v
}

/// On Linux only Steam (Epic and others are used through Heroic, added by hand).
/// In SteamOS Game Mode there are no stores: Steam already is the home screen, Big Picture does
/// not apply and `steam://exit` would end the whole session.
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
        Open::Exe => s
            .exe
            .as_ref()
            .is_some_and(|e| platform::run_program(&e.to_string_lossy(), &[], None)),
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
    // Try them all even if one fails.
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

/// For each store, whether it is running right now (a single process query).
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

/// `"steam.exe","1234","Console","1","45,000 K"` → image names.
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

/// The icon has to be asked to Windows, which takes a moment: call `slow_icon` on a thread.
pub fn has_slow_icon(s: &Store) -> bool {
    cfg!(windows) && s.id == "xbox"
}

/// Logo of the installed Xbox app (a Store package has no `.exe` to take it from).
pub fn slow_icon(s: &Store) -> Option<RgbaImage> {
    #[cfg(windows)]
    {
        if s.id == "xbox" {
            return package_logo("Microsoft.GamingApp");
        }
    }
    let _ = s;
    None
}

#[cfg(windows)]
fn package_logo(name: &str) -> Option<RgbaImage> {
    use std::os::windows::process::CommandExt;
    let script = format!("(Get-AppxPackage {name}).InstallLocation");
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    let root = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    let manifest = std::fs::read_to_string(root.join("AppxManifest.xml")).ok()?;
    let logo = root.join(manifest_logo(&manifest)?);
    let stem = logo.file_stem()?.to_string_lossy().to_ascii_lowercase();
    // The file named in the manifest is a family: `Logo.scale-200.png`, `Logo.targetsize-256…`.
    let best = std::fs::read_dir(logo.parent()?)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter_map(|p| {
            let file = p.file_name()?.to_string_lossy().to_ascii_lowercase();
            let rank = logo_rank(&file, &stem)?;
            let width = image::image_dimensions(&p).ok()?.0;
            Some(((rank, width), p))
        })
        .max_by_key(|(k, _)| *k)?
        .1;
    Some(image::open(best).ok()?.to_rgba8())
}

/// Path of the small square logo in an `AppxManifest.xml`.
#[cfg_attr(not(windows), allow(dead_code))]
fn manifest_logo(xml: &str) -> Option<&str> {
    let rest = xml.split_once("Square44x44Logo=\"")?.1;
    rest.split_once('"').map(|(path, _)| path)
}

/// Which variant suits a dark bar: transparent background first, high-contrast and light never.
#[cfg_attr(not(windows), allow(dead_code))]
fn logo_rank(file: &str, stem: &str) -> Option<u8> {
    let rest = file.strip_prefix(stem)?.strip_suffix(".png")?;
    if rest.contains("contrast") || rest.contains("lightunplated") {
        return None;
    }
    Some(u8::from(rest.contains("altform-unplated")))
}

/// Store icon as installed (no logos are bundled with the program).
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

    /// First icon of an .exe at the requested size, as RGBA.
    pub fn extract(exe: &Path, size: i32) -> Option<RgbaImage> {
        let wide: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: buffers of the stated size; GDI objects are released before returning.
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
                bi.bmiHeader.biHeight = -size; // top-down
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
                    // BGRA → RGBA; old icons without alpha: opaque.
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
    fn stores_of_games() {
        assert_eq!(of_platform("Epic"), Some("epic"));
        assert_eq!(of_platform("App"), None);
    }

    #[test]
    fn package_logo_choice() {
        let xml = r#"<uap:VisualElements Square44x44Logo="Assets\Logo.png" />"#;
        assert_eq!(manifest_logo(xml), Some(r"Assets\Logo.png"));
        assert_eq!(logo_rank("logo.scale-200.png", "logo"), Some(0));
        assert_eq!(
            logo_rank("logo.targetsize-256_altform-unplated.png", "logo"),
            Some(1)
        );
        assert_eq!(logo_rank("logo.contrast-black.png", "logo"), None);
        assert_eq!(logo_rank("other.png", "logo"), None);
    }

    #[test]
    fn process_list() {
        let t = "\"System Idle Process\",\"0\",\"Services\",\"0\",\"8 K\"\r\n\
                 \"steam.exe\",\"4120\",\"Console\",\"1\",\"52,412 K\"\r\n\
                 INFO: No tasks are running\r\n";
        assert_eq!(parse_tasklist(t), ["System Idle Process", "steam.exe"]);
    }
}

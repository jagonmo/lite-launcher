//! Makes games open as a borderless window instead of exclusive full screen, where another
//! window (the quick panel) cannot be drawn without minimizing them. Only engines that keep
//! the choice where it can be changed: Unreal (`GameUserSettings.ini`), Unity (the registry)
//! and Bethesda's (`My Games`; the older ones only know windows with a frame, which
//! `screen::fill_screen` removes once the game is up). The game's program is learned while it runs, whatever store it came from, and
//! its setting is changed before the next start. Only "exclusive" is changed.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// Unreal's and Unity's number for exclusive full screen is 0; both use 1 for borderless.
const UNREAL_KEYS: [&str; 3] = [
    "FullscreenMode",
    "LastConfirmedFullscreenMode",
    "PreferredFullscreenMode",
];

/// A Bethesda game: its program, Steam app, and folders and file of its settings in `My Games`.
#[derive(Debug, PartialEq, Eq)]
struct Bethesda {
    exe: &'static str,
    steam: &'static str,
    folders: &'static [&'static str],
    file: &'static str,
}

const BETHESDA: [Bethesda; 6] = [
    Bethesda {
        exe: "falloutnv.exe",
        steam: "steam:22380",
        folders: &["FalloutNV", "FalloutNV_Epic"],
        file: "FalloutPrefs.ini",
    },
    Bethesda {
        exe: "fallout3.exe",
        steam: "steam:22370",
        folders: &["Fallout3"],
        file: "FalloutPrefs.ini",
    },
    Bethesda {
        exe: "oblivion.exe",
        steam: "steam:22330",
        folders: &["Oblivion"],
        file: "Oblivion.ini",
    },
    Bethesda {
        exe: "tesv.exe",
        steam: "steam:72850",
        folders: &["Skyrim"],
        file: "SkyrimPrefs.ini",
    },
    Bethesda {
        exe: "skyrimse.exe",
        steam: "steam:489830",
        folders: &["Skyrim Special Edition"],
        file: "SkyrimPrefs.ini",
    },
    Bethesda {
        exe: "fallout4.exe",
        steam: "steam:377160",
        folders: &["Fallout4"],
        file: "Fallout4Prefs.ini",
    },
];

fn bethesda(exe: &str) -> Option<&'static Bethesda> {
    let name = split(exe).map_or(exe, |(_, n)| n);
    BETHESDA.iter().find(|b| b.exe.eq_ignore_ascii_case(name))
}

/// Whether the game at `exe` opens in a window with a frame that has to be removed.
pub fn needs_frame_removed(exe: &str) -> bool {
    bethesda(exe).is_some()
}

#[derive(Debug, PartialEq, Eq)]
enum Engine {
    Bethesda(&'static Bethesda),
    /// The project's folder, which holds `Binaries`.
    Unreal(PathBuf),
    /// The `<program>_Data` folder.
    Unity(PathBuf),
}

/// Splits a Windows or Unix path into its folder and last part.
fn split(path: &str) -> Option<(&str, &str)> {
    path.rfind(['\\', '/'])
        .map(|i| (&path[..i], &path[i + 1..]))
}

/// The Unreal project folder of `<project>\Binaries\<platform>\<program>.exe`.
fn unreal_project(exe: &str) -> Option<&str> {
    let (folder, _) = split(exe)?;
    let (binaries, platform) = split(folder)?;
    let (project, name) = split(binaries)?;
    let known = ["win64", "wingdk"].contains(&platform.to_ascii_lowercase().as_str());
    (known && name.eq_ignore_ascii_case("binaries")).then_some(project)
}

fn engine(exe: &str) -> Option<Engine> {
    if let Some(game) = bethesda(exe) {
        return Some(Engine::Bethesda(game));
    }
    if let Some(project) = unreal_project(exe) {
        return Some(Engine::Unreal(PathBuf::from(project)));
    }
    let path = Path::new(exe);
    let data = path
        .parent()?
        .join(format!("{}_Data", path.file_stem()?.to_str()?));
    data.join("app.info")
        .is_file()
        .then_some(Engine::Unity(data))
}

/// The settings with exclusive full screen replaced by borderless; `None` if there is
/// nothing to change.
fn borderless_ini(text: &str) -> Option<String> {
    let mut changed = false;
    let out: String = text
        .split_inclusive('\n')
        .map(|line| {
            let body = line.trim_end_matches(['\r', '\n']);
            match body.split_once('=') {
                Some((key, value)) if UNREAL_KEYS.contains(&key) && value.trim() == "0" => {
                    changed = true;
                    format!("{key}=1{}", &line[body.len()..])
                }
                _ => line.to_string(),
            }
        })
        .collect();
    changed.then_some(out)
}

/// Bethesda's settings as a window of `size`; `None` if there is nothing to change.
fn bethesda_ini(text: &str, size: (u32, u32)) -> Option<String> {
    let mut display = false;
    let out: String = text
        .split_inclusive('\n')
        .map(|line| {
            let body = line.trim_end_matches(['\r', '\n']);
            if body.trim_start().starts_with('[') {
                display = body.trim().eq_ignore_ascii_case("[display]");
            }
            let Some((key, _)) = body.split_once('=').filter(|_| display) else {
                return line.to_string();
            };
            let value = match key.trim().to_ascii_lowercase().as_str() {
                "bfull screen" => 0,
                "bborderless" => 1,
                "isize w" => size.0,
                "isize h" => size.1,
                _ => return line.to_string(),
            };
            format!("{key}={value}{}", &line[body.len()..])
        })
        .collect();
    (out != text).then_some(out)
}

/// Text of an ini file and whether it is UTF-16 (little endian, with a byte order mark).
fn decode(bytes: &[u8]) -> Option<(String, bool)> {
    match bytes.strip_prefix(&[0xFF, 0xFE]) {
        Some(rest) => {
            let units: Vec<u16> = rest
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16(&units).ok().map(|t| (t, true))
        }
        None => String::from_utf8(bytes.to_vec()).ok().map(|t| (t, false)),
    }
}

fn encode(text: &str, utf16: bool) -> Vec<u8> {
    if utf16 {
        [0xFF, 0xFE]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
            .collect()
    } else {
        text.as_bytes().to_vec()
    }
}

/// Rewrites one settings file, keeping a copy of how it was the first time.
fn fix_ini(file: &Path, edit: impl Fn(&str) -> Option<String>) -> std::io::Result<bool> {
    let bytes = std::fs::read(file)?;
    let Some((text, utf16)) = decode(&bytes) else {
        return Ok(false);
    };
    let Some(new) = edit(&text) else {
        return Ok(false);
    };
    let backup = file.with_extension("ini.litegame-backup");
    if !backup.exists() {
        std::fs::write(&backup, &bytes)?;
    }
    std::fs::write(file, encode(&new, utf16))?;
    Ok(true)
}

/// Where an Unreal game may keep its settings.
fn unreal_files(project: &Path, local: Option<&Path>) -> Vec<PathBuf> {
    let name = project
        .to_str()
        .and_then(|p| split(p).map(|(_, n)| n.to_string()));
    let mut saved = vec![project.join("Saved")];
    if let (Some(local), Some(name)) = (local, name) {
        saved.push(local.join(name).join("Saved"));
    }
    saved
        .iter()
        .flat_map(|s| {
            ["Windows", "WindowsNoEditor", "WindowsClient", "WinGDK"]
                .map(|p| s.join("Config").join(p).join("GameUserSettings.ini"))
        })
        .filter(|f| f.is_file())
        .collect()
}

/// The user's Documents folder, which may have been moved (OneDrive does).
#[cfg(windows)]
fn documents() -> Option<PathBuf> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders")
        .and_then(|k| k.get_value::<String, _>("Personal"))
        .map(PathBuf::from)
        .ok()
        .or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Documents")))
}

#[cfg(not(windows))]
fn documents() -> Option<PathBuf> {
    None
}

fn bethesda_files(game: &Bethesda, documents: &Path) -> Vec<PathBuf> {
    game.folders
        .iter()
        .map(|f| documents.join("My Games").join(f).join(game.file))
        .filter(|f| f.is_file())
        .collect()
}

/// These games do not know about display scaling: at 150 % Windows would draw their window
/// small and enlarge it. Sets the compatibility option "application" for it, unless the
/// program already has options of its own.
#[cfg(windows)]
fn ignore_scaling(exe: &str) {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let layers = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers");
    if let Ok((key, _)) = layers {
        if key.get_value::<String, _>(exe).is_err() {
            let _ = key.set_value(exe, &"~ HIGHDPIAWARE");
        }
    }
}

#[cfg(not(windows))]
fn ignore_scaling(_: &str) {}

/// Company and product of a Unity game, from its `app.info`.
fn app_info(text: &str) -> Option<(&str, &str)> {
    let mut lines = text.lines().map(str::trim);
    let (company, product) = (lines.next()?, lines.next()?);
    let usable = |s: &str| !s.is_empty() && !s.contains('\\');
    (usable(company) && usable(product)).then_some((company, product))
}

#[cfg(windows)]
fn fix_unity(data: &Path) -> std::io::Result<bool> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_DWORD};
    use winreg::RegKey;

    let info = std::fs::read_to_string(data.join("app.info"))?;
    let Some((company, product)) = app_info(&info) else {
        return Ok(false);
    };
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
        format!("Software\\{company}\\{product}"),
        KEY_READ | KEY_SET_VALUE,
    )?;
    let mut changed = false;
    let names: Vec<String> = key
        .enum_values()
        .filter_map(Result::ok)
        .filter(|(name, value)| {
            // The name ends in a hash that differs between Unity versions.
            name.starts_with("Screenmanager Fullscreen mode_h") && value.vtype == REG_DWORD
        })
        .map(|(name, _)| name)
        .collect();
    for name in names {
        if key.get_value::<u32, _>(&name)? == 0 {
            key.set_value(&name, &1u32)?;
            changed = true;
        }
    }
    Ok(changed)
}

#[cfg(not(windows))]
fn fix_unity(data: &Path) -> std::io::Result<bool> {
    // Only the file is checked: there is no registry to change.
    let info = std::fs::read_to_string(data.join("app.info"))?;
    let _ = app_info(&info);
    Ok(false)
}

fn parse(text: &str) -> serde_json::Map<String, Value> {
    serde_json::from_str(text).unwrap_or_default()
}

fn list_file() -> PathBuf {
    crate::platform::config_dir_in_use().join("executables.json")
}

/// Remembers which program a game runs, if it is one that can be made borderless.
pub fn learn(id: &str, exe: &str) {
    if engine(exe).is_none() {
        return;
    }
    let file = list_file();
    let mut all = parse(&std::fs::read_to_string(&file).unwrap_or_default());
    if all.get(id).and_then(Value::as_str) == Some(exe) {
        return;
    }
    all.insert(id.to_string(), Value::from(exe));
    if let Err(e) = std::fs::write(&file, Value::Object(all).to_string()) {
        crate::buttons::note(&format!("borderless: not saved: {e}"));
    }
}

/// What a game puts up with when the quick panel opens over it, learned by seeing it minimize.
pub mod care {
    /// The panel takes the focus, so that the game stops reading the controller.
    pub const NONE: u64 = 0;
    /// It minimizes without the focus: the panel leaves it alone.
    pub const KEEP_FOCUS: u64 = 1;
    /// Also out of exclusive full screen, with Alt+Enter.
    pub const ALT_ENTER: u64 = 2;
    /// Nothing helped.
    pub const HOPELESS: u64 = 3;

    /// What to try after it minimized; `exclusive` if it was seen in exclusive full screen,
    /// where the focus is never taken and so cannot be the reason.
    pub fn next(now: u64, exclusive: bool) -> u64 {
        match now {
            NONE if !exclusive => KEEP_FOCUS,
            NONE | KEEP_FOCUS => ALT_ENTER,
            _ => HOPELESS,
        }
    }
}

fn care_file() -> PathBuf {
    crate::platform::config_dir_in_use().join("game-windows.json")
}

/// The `care` a game needs.
pub fn care_of(id: &str) -> u64 {
    let all = parse(&std::fs::read_to_string(care_file()).unwrap_or_default());
    all.get(id).and_then(Value::as_u64).unwrap_or(care::NONE)
}

pub fn set_care(id: &str, care: u64) {
    let file = care_file();
    let mut all = parse(&std::fs::read_to_string(&file).unwrap_or_default());
    all.insert(id.to_string(), Value::from(care));
    if let Err(e) = std::fs::write(&file, Value::Object(all).to_string()) {
        crate::buttons::note(&format!("borderless: not saved: {e}"));
    }
}

/// Before a game starts: switches it from exclusive full screen to borderless, if its
/// program is already known. `size` is the resolution it will run at.
pub fn apply(id: &str, size: (u32, u32)) {
    let all = parse(&std::fs::read_to_string(list_file()).unwrap_or_default());
    let exe = all.get(id).and_then(Value::as_str);
    // Steam's are known without having seen them run.
    let by_id = || BETHESDA.iter().find(|b| b.steam == id);
    let known = exe.and_then(engine);
    let Some(engine) = known.or_else(|| by_id().map(Engine::Bethesda)) else {
        return;
    };
    let results = match engine {
        Engine::Bethesda(game) => {
            if let Some(exe) = exe {
                ignore_scaling(exe);
            }
            let files = documents().map_or(Vec::new(), |d| bethesda_files(game, &d));
            if files.is_empty() {
                crate::buttons::note(&format!("borderless: no {}", game.file));
            }
            files
                .iter()
                .map(|f| fix_ini(f, |t| bethesda_ini(t, size)))
                .collect()
        }
        Engine::Unreal(project) => {
            let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
            unreal_files(&project, local.as_deref())
                .iter()
                .map(|f| fix_ini(f, borderless_ini))
                .collect()
        }
        Engine::Unity(data) => vec![fix_unity(&data)],
    };
    for result in results {
        match result {
            Ok(true) => crate::buttons::note("borderless: set"),
            Ok(false) => crate::buttons::note("borderless: already set"),
            Err(e) => crate::buttons::note(&format!("borderless: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreal_layout() {
        assert_eq!(
            unreal_project(r"D:\Games\Khazan\BBQ\Binaries\Win64\BBQ-Win64-Shipping.exe"),
            Some(r"D:\Games\Khazan\BBQ")
        );
        assert_eq!(unreal_project(r"D:\Games\Hades\x64\Hades.exe"), None);
        assert_eq!(unreal_project("Hades.exe"), None);
    }

    #[test]
    fn only_exclusive_is_changed() {
        assert_eq!(
            borderless_ini("[a]\r\nFullscreenMode=0\r\nPreferredFullscreenMode=2\r\n").as_deref(),
            Some("[a]\r\nFullscreenMode=1\r\nPreferredFullscreenMode=2\r\n")
        );
        assert_eq!(
            borderless_ini("FullscreenMode=1\nOtherFullscreenMode=0\n"),
            None
        );
    }

    #[test]
    fn bethesda_games() {
        let nv = bethesda(r"D:\Steam\steamapps\common\Fallout New Vegas\FalloutNV.exe");
        assert_eq!(nv.map(|b| b.steam), Some("steam:22380"));
        assert!(!needs_frame_removed(r"D:\x\FalloutNVLauncher.exe"));
        let ini = "[Display]\r\niSize H=800\r\nbFull Screen=1\r\niSize W=1280\r\n\
                   [Other]\r\niSize W=5\r\n";
        let new = "[Display]\r\niSize H=1080\r\nbFull Screen=0\r\niSize W=1920\r\n\
                   [Other]\r\niSize W=5\r\n";
        assert_eq!(bethesda_ini(ini, (1920, 1080)).as_deref(), Some(new));
        assert_eq!(bethesda_ini(new, (1920, 1080)), None);
    }

    #[test]
    fn care_grows_until_nothing_is_left() {
        assert_eq!(care::next(care::NONE, false), care::KEEP_FOCUS);
        assert_eq!(care::next(care::NONE, true), care::ALT_ENTER);
        assert_eq!(care::next(care::KEEP_FOCUS, false), care::ALT_ENTER);
        assert_eq!(care::next(care::ALT_ENTER, true), care::HOPELESS);
        assert_eq!(care::next(care::HOPELESS, true), care::HOPELESS);
    }

    #[test]
    fn utf16_settings_stay_utf16() {
        let bytes = encode("FullscreenMode=0\r\n", true);
        assert_eq!(decode(&bytes), Some(("FullscreenMode=0\r\n".into(), true)));
    }

    #[test]
    fn unity_names() {
        assert_eq!(
            app_info("Team Cherry\r\nHollow Knight\r\n"),
            Some(("Team Cherry", "Hollow Knight"))
        );
        assert_eq!(app_info("only one line"), None);
        assert_eq!(app_info("a\\b\nc"), None);
    }

    #[test]
    fn rewrites_a_file_and_keeps_a_copy() {
        let dir = std::env::temp_dir().join(format!("litegame-borderless-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("GameUserSettings.ini");
        std::fs::write(&file, "FullscreenMode=0\n").unwrap();
        assert!(fix_ini(&file, borderless_ini).unwrap());
        assert!(!fix_ini(&file, borderless_ini).unwrap());
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "FullscreenMode=1\n"
        );
        let backup = file.with_extension("ini.litegame-backup");
        assert_eq!(
            std::fs::read_to_string(backup).unwrap(),
            "FullscreenMode=0\n"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

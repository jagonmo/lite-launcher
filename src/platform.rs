//! Everything that depends on the operating system lives here.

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

/// Steam is running right now (Steam writes its pid to the registry and clears it on exit).
/// After a Steam crash the pid can be stale; callers only use this to be more careful.
#[cfg(windows)]
pub fn steam_active() -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam\ActiveProcess")
        .and_then(|k| k.get_value::<u32, _>("pid"))
        .is_ok_and(|pid| pid != 0)
}

#[cfg(not(windows))]
pub fn steam_active() -> bool {
    false
}

/// App id of the Steam game running now (`None` if none or unknown).
#[cfg(windows)]
pub fn steam_running_app() -> Option<u32> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam")
        .and_then(|k| k.get_value::<u32, _>("RunningAppID"))
        .ok()
        .filter(|&id| id != 0)
}

/// Whether Steam's servers can be reached. Blocks up to ~2 s: call it off the main thread.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn steam_reachable() -> bool {
    use std::net::{TcpStream, ToSocketAddrs};
    use std::time::Duration;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let ok = ("steamcommunity.com", 443)
            .to_socket_addrs()
            .ok()
            .and_then(|mut a| a.next())
            .is_some_and(|a| TcpStream::connect_timeout(&a, Duration::from_millis(1500)).is_ok());
        let _ = tx.send(ok);
    });
    // DNS has no timeout of its own: give up after 2 s and assume offline.
    rx.recv_timeout(Duration::from_secs(2)).unwrap_or(false)
}

/// Asks the OS to take back the memory this process is no longer using (called while a game
/// is in the foreground, after the texture caches are dropped).
#[cfg(windows)]
pub fn trim_memory() {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    // SAFETY: (usize::MAX, usize::MAX) on the current process means "trim the working set".
    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

#[cfg(not(windows))]
pub fn trim_memory() {}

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
    // ~/.steam/steam is usually a link to ~/.local/share/Steam: dedupe by real path.
    let mut seen = std::collections::HashSet::new();
    candidates
        .into_iter()
        .filter(|p| p.join("steamapps").is_dir())
        .filter(|p| seen.insert(std::fs::canonicalize(p).unwrap_or_else(|_| p.clone())))
        .collect()
}

// ------------------------------------------------------------ running things

/// Starts a process without waiting; a thread reaps it when it ends so no zombies are left.
fn spawn_detached(mut cmd: Command) -> std::io::Result<()> {
    let mut child = cmd.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Working directory: the given one, or the executable's own folder if it is a path.
fn workdir_for(program: &str, workdir: Option<&Path>) -> Option<PathBuf> {
    if let Some(d) = workdir {
        return Some(d.to_path_buf());
    }
    let p = Path::new(program);
    if p.is_absolute() {
        p.parent().map(Path::to_path_buf)
    } else {
        None // command on the PATH (e.g. "flatpak"): current directory
    }
}

/// Opens a URI (steam://, com.epicgames.launcher://) with the associated program, without a console.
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

/// When Explorer was started only so that a Store app could be opened; `None` otherwise.
#[cfg(windows)]
static BORROWED_SHELL: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

#[cfg(windows)]
fn borrowed_since() -> std::sync::MutexGuard<'static, Option<std::time::Instant>> {
    // Nothing is left half done if a holder panicked: it is one value.
    BORROWED_SHELL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether the desktop was started just for a Store app; asking forgets it.
#[cfg(windows)]
pub fn take_borrowed_shell() -> bool {
    borrowed_since().take().is_some()
}

/// Whether the desktop has been on loan long enough for its app to have opened.
#[cfg(windows)]
pub fn borrowed_shell_settled() -> bool {
    const OPENING: std::time::Duration = std::time::Duration::from_secs(12);
    borrowed_since().is_some_and(|t| t.elapsed() >= OPENING)
}

/// Store apps (the Xbox app, Game Pass games) cannot be opened without the desktop shell,
/// which console mode closes ("Class not registered"). Starts it first, then the app.
/// Returns `false` when that is not the case and the app can be opened as usual.
#[cfg(windows)]
fn open_with_borrowed_shell(program: &str, args: &[String]) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetShellWindow;
    // SAFETY: only returns a window handle, null when no desktop shell runs.
    let no_shell = || unsafe { GetShellWindow() }.is_null();
    let store_app = program.eq_ignore_ascii_case("explorer.exe")
        && args
            .first()
            .is_some_and(|a| a.starts_with(r"shell:AppsFolder"));
    if !store_app || !no_shell() {
        return false;
    }
    let args = args.to_vec();
    std::thread::spawn(move || {
        *borrowed_since() = Some(std::time::Instant::now());
        mark_explorer_start();
        let _ = spawn_detached(Command::new("explorer.exe"));
        for _ in 0..40 {
            if !no_shell() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        // The shell needs a moment more before it can start apps.
        std::thread::sleep(std::time::Duration::from_secs(1));
        let mut app = Command::new("explorer.exe");
        app.args(&args);
        let _ = spawn_detached(app);
    });
    true
}

/// Runs a program, shortcut or command added by the user.
#[cfg(windows)]
pub fn run_program(program: &str, args: &[String], workdir: Option<&Path>) -> bool {
    if open_with_borrowed_shell(program, args) {
        return true;
    }
    use std::os::windows::process::CommandExt;
    const ERROR_ELEVATION_REQUIRED: i32 = 740;
    let dir = workdir_for(program, workdir);
    let ext = Path::new(program)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    let via_shell = matches!(
        ext.as_deref(),
        Some("lnk" | "url" | "bat" | "cmd" | "gfnpc")
    );

    if !via_shell {
        let mut c = Command::new(program);
        c.args(args);
        if let Some(d) = &dir {
            c.current_dir(d);
        }
        match spawn_detached(c) {
            Ok(()) => return true,
            // Needs admin: open it through the shell so Windows shows the UAC prompt.
            Err(e) if e.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED) => {}
            Err(_) => return false,
        }
    }
    // `start` uses ShellExecute: opens shortcuts, .bat files and programs that need admin.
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

/// Runs a program, AppImage, script or PATH command added by the user.
#[cfg(not(windows))]
pub fn run_program(program: &str, args: &[String], workdir: Option<&Path>) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let p = Path::new(program);
    let not_executable = p.is_file()
        && p.metadata()
            .map(|m| m.permissions().mode() & 0o111 == 0)
            .unwrap_or(false);
    if not_executable {
        // A file without execute permission: open it with the associated app.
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

// ---------------------------------------------------------------- Game Mode

/// Whether we run inside SteamOS Game Mode (or any gamescope session, such as Bazzite's or
/// ChimeraOS's). There Steam is the system shell: closing it ends the session.
/// `LITELAUNCHER_GAMEMODE=1` / `=0` forces it (useful for testing).
#[cfg_attr(windows, allow(dead_code))] // there is no Game Mode on Windows
pub fn game_mode() -> bool {
    game_mode_from(|k| std::env::var(k).ok())
}

/// `game_mode` from a function that reads environment variables (for the tests).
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

/// Whether the boot animation would play unseen: our window is not in front yet or, as the home
/// app of Xbox mode (a packaged app), Windows' own splash screen may still be covering it.
#[cfg(windows)]
pub fn boot_hidden(waited: std::time::Duration) -> bool {
    use std::time::Duration;
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };
    /// Never wait longer than this: something else may keep the front.
    const LIMIT: Duration = Duration::from_secs(8);
    const SPLASH: Duration = Duration::from_millis(1500);
    let mut owner = 0;
    // SAFETY: the number is valid to fill.
    let front = unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut owner);
        owner == GetCurrentProcessId()
    };
    waited < LIMIT && (!front || (is_packaged() && waited < SPLASH))
}

#[cfg(not(windows))]
pub fn boot_hidden(_: std::time::Duration) -> bool {
    false
}

/// The flag of the desktop's shortcut: back to console mode.
pub const FROM_DESKTOP_FLAG: &str = "--from-desktop";

/// Puts a "LiteGame" shortcut on the desktop, or updates the one there. Does not wait for it.
#[cfg(windows)]
pub fn add_desktop_shortcut() {
    use std::os::windows::process::CommandExt;
    // The paths go in the environment, so nothing in them can be taken for code.
    const SCRIPT: &str = "$s = New-Object -ComObject WScript.Shell; \
        $l = $s.CreateShortcut((Join-Path $s.SpecialFolders('Desktop') 'LiteGame.lnk')); \
        $l.TargetPath = $env:LITEGAME_EXE; $l.Arguments = $env:LITEGAME_ARGS; \
        $l.WorkingDirectory = Split-Path $env:LITEGAME_EXE; $l.Save()";
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let made = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("LITEGAME_EXE", exe)
        .env("LITEGAME_ARGS", FROM_DESKTOP_FLAG)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn();
    if let Err(e) = made {
        crate::buttons::note(&format!("desktop: no shortcut: {e}"));
    }
}

/// Starting Explorer inside Xbox mode makes Windows start its home app, LiteGame, once more.
/// That copy would close the desktop that was just asked for, so the one asking leaves a mark.
/// The time goes inside the file: emptying an already empty one need not change its date.
#[cfg(windows)]
pub fn mark_explorer_start() {
    if let Err(e) = std::fs::write(explorer_mark(), unix_seconds().to_string()) {
        crate::buttons::note(&format!("desktop: no mark: {e}"));
    }
}

/// Whether this copy was started by that, and has nothing to do.
#[cfg(windows)]
pub fn explorer_just_started() -> bool {
    std::fs::read_to_string(explorer_mark()).is_ok_and(|t| is_recent(&t, unix_seconds()))
}

#[cfg(not(windows))]
pub fn explorer_just_started() -> bool {
    false
}

#[cfg(windows)]
fn unix_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Whether a mark with the time `text` still counts at `now`.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_recent(text: &str, now: u64) -> bool {
    const ECHO: u64 = 20;
    text.trim()
        .parse::<u64>()
        .ok()
        .and_then(|t| now.checked_sub(t))
        .is_some_and(|age| age < ECHO)
}

#[cfg(windows)]
fn explorer_mark() -> PathBuf {
    config_dir_in_use().join("explorer-start")
}

#[cfg(windows)]
pub fn is_packaged() -> bool {
    use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
    let mut length = 0;
    // SAFETY: a null buffer only asks for the length; 15700 means "not in a package".
    unsafe { GetCurrentPackageFullName(&mut length, std::ptr::null_mut()) != 15700 }
}

#[cfg(not(windows))]
pub fn is_packaged() -> bool {
    false
}

// ----------------------------------------------------------- configuration

/// `games.json`: next to the executable if it already exists there (portable mode); otherwise in
/// the user's config folder. `LITELAUNCHER_CONFIG` lets you point to another path.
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

/// Folder where games.json, settings.json and state.json live.
pub fn config_dir_in_use() -> PathBuf {
    config_file()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(config_dir)
}

#[cfg(windows)]
fn config_dir() -> PathBuf {
    // %APPDATA%\LiteGame
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    app_dir(&base, "LiteGame", "LiteLauncher")
}

#[cfg(not(windows))]
fn config_dir() -> PathBuf {
    // $XDG_CONFIG_HOME/litegame (usually ~/.config/litegame)
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    app_dir(&base, "litegame", "litelauncher")
}

/// The app's folder under `base`. Installs from before the rename keep using their old folder,
/// so settings, favorites and wallpapers are not lost.
fn app_dir(base: &Path, name: &str, old: &str) -> PathBuf {
    let (new, old) = (base.join(name), base.join(old));
    if !new.exists() && old.is_dir() {
        old
    } else {
        new
    }
}

// ----------------------------------------------------------------- fonts

/// Candidate system font paths (the LITELAUNCHER_FONT variable takes priority).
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
    fn explorer_marks_expire() {
        assert!(is_recent("100", 100));
        assert!(is_recent("100\n", 119));
        assert!(!is_recent("100", 120));
        assert!(!is_recent("100", 99));
        assert!(!is_recent("", 100));
    }

    #[test]
    fn detects_game_mode() {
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
    fn forced_game_mode() {
        let gs = ("XDG_CURRENT_DESKTOP", "gamescope");
        assert!(!game_mode_from(env(&[gs, ("LITELAUNCHER_GAMEMODE", "0")])));
        assert!(game_mode_from(env(&[("LITELAUNCHER_GAMEMODE", "1")])));
        assert!(game_mode_from(env(&[
            gs,
            ("LITELAUNCHER_GAMEMODE", "other")
        ])));
    }

    #[test]
    fn old_config_folder_is_kept() {
        let base = std::env::temp_dir().join(format!("litegame-dir-{}", std::process::id()));
        std::fs::create_dir_all(base.join("Old")).unwrap();
        assert_eq!(app_dir(&base, "New", "Old"), base.join("Old"));
        std::fs::create_dir_all(base.join("New")).unwrap();
        assert_eq!(app_dir(&base, "New", "Old"), base.join("New"));
        std::fs::remove_dir_all(&base).unwrap();
        assert_eq!(app_dir(&base, "New", "Old"), base.join("New"));
    }
}

//! Automatic cleanup in console mode: every program in our session that is not part of
//! Windows, a driver, a store, an anti-cheat or a game is closed. Decided by rules, so no
//! list has to be kept up to date; `keep.txt` (next to games.json, one program per line)
//! saves anything the rules get wrong. Services are not touched (that takes admin rights).

/// Home-app tools that bring LiteGame up in the Xbox full screen experience.
const HOME_APPS: [&str; 2] = ["anyfse.exe", "anyfse.service.exe"];

/// Parts of Windows that a console does without.
const NOT_NEEDED: [&str; 6] = [
    "phoneexperiencehost.exe",
    "searchhost.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "widgets.exe",
    "widgetservice.exe",
];

/// Programs that get us onto the screen: AnyFSE makes LiteGame the home app of Xbox mode.
const NEEDED_PROGRAMS: [&str; 2] = ["anyfse.exe", "anyfse.service.exe"];

/// Folders (anywhere in the path) of what a game may need.
const NEEDED_FOLDERS: [&str; 21] = [
    r"\amazon games\",
    r"\amd\",
    r"\battle.net\",
    r"\rockstar games\",
    r"\asus\",
    r"\battleye\",
    r"\dolby",
    r"\ea games\",
    r"\easyanticheat",
    r"\electronic arts\",
    r"\epic games\",
    r"\gog galaxy\",
    r"\gog games\",
    r"\nvidia",
    r"\realtek\",
    r"\steam\",
    r"\steamapps\",
    r"\ubisoft",
    r"\xboxgames\",
    "microsoft.gamingapp",
    "microsoft.gamingservices",
];

/// What the rules have to go by besides the program itself.
#[derive(Default)]
struct Keep {
    /// The Windows folder, lowercase.
    windows: String,
    /// Program names to leave alone (ours and those in `keep.txt`), lowercase.
    names: Vec<String>,
    /// Folders of games added by hand, lowercase.
    folders: Vec<String>,
}

fn file_name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

/// Whether the program at `path` (lowercase) is to be closed.
fn closes(path: &str, keep: &Keep) -> bool {
    let name = file_name(path);
    // A path that cannot be read belongs to something protected.
    if path.is_empty() || NEEDED_PROGRAMS.contains(&name) || keep.names.iter().any(|n| n == name) {
        return false;
    }
    if NOT_NEEDED.contains(&name) {
        return true;
    }
    let inside = |folder: &str| {
        !folder.is_empty() && path.starts_with(&format!("{}\\", folder.trim_end_matches('\\')))
    };
    !(inside(&keep.windows)
        || NEEDED_FOLDERS.iter().any(|f| path.contains(f))
        || keep.folders.iter().any(|f| inside(f)))
}

/// The names in `keep.txt`: one per line, `#` for comments.
fn names(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| l.trim().to_lowercase())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

/// The folder of a program added by hand, unless it is a whole drive.
fn folder(path: &str) -> Option<String> {
    let path = path.to_lowercase();
    let (folder, name) = path.rsplit_once('\\')?;
    (name.ends_with(".exe") && folder.contains('\\')).then(|| folder.to_string())
}

#[cfg(windows)]
pub use os::sweep;

#[cfg(not(windows))]
pub fn sweep() {}

#[cfg(windows)]
mod os {
    use super::*;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::K32EnumProcesses;
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };

    fn rules() -> Keep {
        let dir = crate::platform::config_dir_in_use();
        let mut names = names(&std::fs::read_to_string(dir.join("keep.txt")).unwrap_or_default());
        if let Ok(exe) = std::env::current_exe() {
            names.push(file_name(&exe.to_string_lossy()).to_lowercase());
        }
        let folders = crate::library::custom::load(&dir.join("games.json"))
            .iter()
            .filter_map(crate::library::custom::entry_path)
            .filter_map(folder)
            .collect();
        Keep {
            windows: std::env::var("SystemRoot")
                .unwrap_or_else(|_| r"C:\Windows".into())
                .to_lowercase(),
            names,
            folders,
        }
    }

    fn session(process: u32) -> Option<u32> {
        let mut id = 0;
        // SAFETY: `id` is a valid number to fill.
        (unsafe { ProcessIdToSessionId(process, &mut id) } != 0).then_some(id)
    }

    /// Closes what the rules say, and writes down what it was.
    pub fn sweep() {
        let keep = rules();
        let mut ids = vec![0u32; 2048];
        let mut used = 0;
        // SAFETY: the size passed is that of the buffer.
        let ok =
            unsafe { K32EnumProcesses(ids.as_mut_ptr(), (ids.len() * 4) as u32, &mut used) != 0 };
        if !ok {
            return;
        }
        ids.truncate(used as usize / 4);
        // SAFETY: only returns a number.
        let us = unsafe { GetCurrentProcessId() };
        let mut front = 0;
        // SAFETY: a null window leaves `front` at zero.
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut front) };
        let mine = session(us);
        let mut closed = Vec::new();
        for id in ids {
            // Services and other users stay, and so does whatever is being used.
            if id == us || id == front || session(id) != mine {
                continue;
            }
            // SAFETY: the buffer holds `len` characters, and the handle is closed once.
            unsafe {
                let handle =
                    OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE, 0, id);
                if handle.is_null() {
                    continue;
                }
                let mut name = [0u16; 1024];
                let mut len = name.len() as u32;
                if QueryFullProcessImageNameW(handle, 0, name.as_mut_ptr(), &mut len) == 0 {
                    len = 0;
                }
                let path = String::from_utf16_lossy(&name[..len as usize]).to_lowercase();
                if closes(&path, &keep) && TerminateProcess(handle, 0) != 0 {
                    closed.push(file_name(&path).to_string());
                }
                CloseHandle(handle);
            }
        }
        crate::buttons::note(&format!("cleanup: {} closed", closed.len()));
        closed.sort();
        closed.dedup();
        for line in closed.chunks(3) {
            crate::buttons::note(&format!("  {}", line.join(", ")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keep() -> Keep {
        Keep {
            windows: r"c:\windows".into(),
            names: names("# mine\nRTSS.exe\n"),
            folders: folder(r"D:\Emu\Moonlight\moonlight.exe")
                .into_iter()
                .collect(),
        }
    }

    #[test]
    fn needed_programs_stay() {
        for path in [
            "",
            r"c:\windows\system32\audiodg.exe",
            r"c:\program files (x86)\steam\steam.exe",
            r"d:\library\steamapps\common\blasphemous\blasphemous.exe",
            r"c:\program files (x86)\easyanticheat_eos\service.exe",
            r"d:\emu\moonlight\moonlight.exe",
            r"c:\tools\rtss.exe",
            r"c:\program files\anyfse\anyfse.exe",
        ] {
            assert!(!closes(path, &keep()), "{path}");
        }
    }

    #[test]
    fn the_rest_is_closed() {
        for path in [
            r"c:\users\me\appdata\local\microsoft\onedrive\onedrive.exe",
            r"c:\program files (x86)\microsoft\edgewebview\application\msedgewebview2.exe",
            r"c:\windows\systemapps\search\searchhost.exe",
            r"c:\windowsold\thing.exe",
        ] {
            assert!(closes(path, &keep()), "{path}");
        }
    }

    #[test]
    fn a_whole_drive_is_not_a_game_folder() {
        assert_eq!(folder(r"D:\game.exe"), None);
        assert_eq!(folder(r"C:\Users\me\Desktop\game.lnk"), None);
    }
}

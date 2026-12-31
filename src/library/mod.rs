//! Reads installed libraries straight from disk/registry,
//! without opening any launcher, plus the games/apps the user adds.

pub mod custom;
pub mod ea;
pub mod epic;
pub mod gfn;
pub mod gog;
pub mod heroic;
pub mod steam;
pub mod ubisoft;
pub mod vdf;
pub mod xbox;

use std::fmt;
use std::path::PathBuf;

/// How a game is opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// URI with its own protocol (e.g. `steam://rungameid/620`).
    Uri(String),
    /// Executable, shortcut or command on the PATH (e.g. `flatpak`).
    Exec {
        program: String,
        args: Vec<String>,
        workdir: Option<PathBuf>,
    },
}

impl fmt::Display for Launch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Launch::Uri(u) => write!(f, "{u}"),
            Launch::Exec { program, args, .. } if args.is_empty() => write!(f, "{program}"),
            Launch::Exec { program, args, .. } => write!(f, "{program} {}", args.join(" ")),
        }
    }
}

/// Art available on disk (whatever exists; anything missing is drawn with a fallback).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Art {
    /// Vertical cover (600×900 on Steam).
    pub cover: Option<PathBuf>,
    /// Wide background art (hero).
    pub hero: Option<PathBuf>,
    /// Title logo with transparency.
    pub logo: Option<PathBuf>,
}

/// A game (or app), whatever the platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    /// Stable identifier: "steam:620", "epic:Dove", "pc:<path>".
    pub id: String,
    pub name: String,
    /// Label shown: "Steam", "Epic", "PC", or whatever the user sets.
    pub platform: String,
    pub launch: Launch,
    pub art: Art,
    /// Last played (Unix seconds; 0 = never or unknown).
    pub last_played: i64,
}

/// Every source, sorted by name. "Played" dates combine what the platform
/// reports with what LiteLauncher recorded when launching.
pub fn scan_all() -> Vec<Game> {
    let mut all = steam::scan(&crate::platform::steam_roots());
    all.extend(epic::scan());
    all.extend(xbox::scan());
    all.extend(gog::scan());
    all.extend(ea::scan());
    all.extend(ubisoft::scan());
    all.extend(gfn::scan());
    all.extend(heroic::scan());
    epic::add_manual(&mut all, custom::load(&crate::platform::config_file()));
    crate::artfetch::apply(&mut all, &crate::artfetch::root());
    let played = crate::state::load_played();
    for g in &mut all {
        if let Some(t) = played.get(&g.id) {
            g.last_played = g.last_played.max(*t);
        }
    }
    all.sort_by_key(|g| g.name.to_lowercase());
    all
}

/// On Windows, a Steam game is launched with `steam.exe -silent -applaunch <id>`: if Steam was
/// not running it starts in the tray only, with no window or Big Picture. `None` if not applicable.
#[cfg(windows)]
fn steam_silent(uri: &str) -> Option<bool> {
    let id = steam_appid(uri)?;
    let root = crate::platform::steam_roots().into_iter().next()?;
    let exe = root.join("steam.exe");
    if !exe.is_file() {
        return None;
    }
    let id = id.to_string();
    // Without internet, Steam would stop to ask about offline mode: check first (on a thread,
    // since it can take up to 2 s) and start it straight in offline mode. Only matters when
    // Steam is not running yet; a running Steam just forwards -applaunch.
    std::thread::spawn(move || {
        let offline = !crate::platform::steam_active() && !crate::platform::steam_reachable();
        crate::platform::run_program(
            &exe.to_string_lossy(),
            &steam_args(&id, offline),
            Some(&root),
        );
    });
    Some(true)
}

#[cfg(not(windows))]
fn steam_silent(_uri: &str) -> Option<bool> {
    None
}

/// Arguments for `steam.exe`: silent start, offline mode if there is no internet, then the game.
#[cfg_attr(not(windows), allow(dead_code))]
fn steam_args(id: &str, offline: bool) -> Vec<String> {
    let mut v = vec!["-silent".to_string()];
    if offline {
        v.push("-offlinemode".into());
    }
    v.extend(["-applaunch".to_string(), id.to_string()]);
    v
}

/// `steam://rungameid/620` → `620` (numeric Steam appids only).
#[cfg_attr(not(windows), allow(dead_code))]
fn steam_appid(uri: &str) -> Option<&str> {
    let id = uri.strip_prefix("steam://rungameid/")?;
    // "Non-Steam" shortcuts use 64-bit ids, which -applaunch does not accept.
    id.parse::<u32>().ok().map(|_| id)
}

pub fn launch(game: &Game) -> bool {
    let ok = match &game.launch {
        Launch::Uri(u) => steam_silent(u).unwrap_or_else(|| crate::platform::open_uri(u)),
        Launch::Exec {
            program,
            args,
            workdir,
        } => crate::platform::run_program(program, args, workdir.as_deref()),
    };
    if ok {
        crate::state::record_played(&game.id);
    }
    ok
}

#[cfg(test)]
mod launch_tests {
    #[test]
    fn steam_args_offline_or_not() {
        assert_eq!(
            super::steam_args("620", false),
            ["-silent", "-applaunch", "620"]
        );
        assert_eq!(
            super::steam_args("620", true),
            ["-silent", "-offlinemode", "-applaunch", "620"]
        );
    }

    #[test]
    fn steam_appid_parsing() {
        assert_eq!(super::steam_appid("steam://rungameid/620"), Some("620"));
        assert_eq!(super::steam_appid("steam://rungameid/"), None);
        assert_eq!(
            super::steam_appid("steam://rungameid/12345678901234567890x"),
            None
        );
        assert_eq!(super::steam_appid("com.epicgames.launcher://apps/x"), None);
    }
}

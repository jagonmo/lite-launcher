# Architecture

How LiteLauncher is put together. To use it, see the [README](../README.md); to build, test and
release, see [DEVELOPMENT.md](DEVELOPMENT.md).

## Design goals

1. **Lightweight.** A single binary, few dependencies, no UI framework or async runtime.
   On Windows SDL2 is compiled into the `.exe`.
2. **Zero usage at rest.** It only redraws if something changed or is animating.
3. **Stay out of the game's way.** With a game in the foreground nothing is drawn, the
   controller is ignored and animated wallpapers pause.
4. **Don't open launchers.** Libraries are read straight from disk and the registry.
5. **Don't break the user's files.** `games.json` and `settings.json` are also edited by hand.

## Overall flow

```
main()
 ├─ windowless options: --add, --config, --launch, --list  → exit before starting SDL
 ├─ SDL: window (full screen or --windowed/--size), accelerated canvas (or software)
 ├─ background threads: art::Loader (2 threads), status::spawn_monitor, stores, animated wallpaper
 ├─ App::new(...)  → set_stores, load_wallpaper, rescan (or --demo)
 ├─ --screenshot: navigates to the requested focus, waits for art, saves a BMP and exits
 └─ run(): event loop
```

### The loop (`main.rs::run`)

Each iteration:

1. `app.poll_background()` collects what arrived from the threads (art, network, stores,
   animated wallpaper frames).
2. If the window has focus and `app.dirty || app.animating`, it draws a frame.
3. It waits for the next event with `wait_event_timeout`. The timeout is the minimum of: the next
   minute change (clock), 16 ms while animating, the repeat of a held direction, the end of a
   status message and `App::next_wake()` (next animated wallpaper frame).
4. It processes that event and every pending one with `handle()`.
5. Key/D-pad repeat (350 ms delay, then every 110 ms), status message expiry and clock tick.

Threads wake the loop by pushing a custom SDL event (`Wake`) through the `waker` in `main.rs`;
that way the main thread can sleep without polling.

`LITELAUNCHER_TRACE=1` prints why each frame is drawn (`dirty`, `animating`, `anim_reason`).
At rest nothing should be printed.

### Input

`handle()` turns SDL events into `App` calls:

| Event | Call |
|-------|------|
| D-pad, arrows, left stick (threshold 16000), wheel | `App::step(Dir)` |
| A / Enter / left click | `confirm()` / `click()` |
| B / Esc / Backspace | `back()` (Esc on Home opens Settings) |
| Y / F5 | `rescan()` |
| X / X key / right click | `secondary()` / `right_click()` (close store) |
| Start / Back | `toggle_settings()` |
| Mouse motion | `hover()` |
| Touch | `touch_down/move/up()` (`ui/touch.rs`): tap = click, drag = scroll, flick keeps going |
| File dropped on the window | `library::custom::add` → `games.json` |
| `FocusGained` | `focus_regained()` (reload if memory was released, maybe close Steam), `rescan()` on a thread, refresh stores |
| `FocusLost` | `focus_lost()`: after 8 s without focus, `release_memory()` drops the texture caches; releases held directions |

Each event calls `used()` with the device that produced it (`input::InputKind`); that switches
the on-screen button glyphs and shows or hides the cursor. The controller type is detected with
`SDL_GameControllerTypeForIndex` and, if SDL does not know it, by name.

## `App` (`ui.rs`)

A single `struct App` holds the state and the drawing. Its parts:

- **Library:** `games`, and the derived `recents` (featured card + side cards) and `rows`
  (one row per platform).
- **Navigation:** `screen` (`Home` / `Settings`), `focus: Option<Focus>` with
  `Feature | Side(k) | Row(r, c) | Store(i)`, animated `row_scroll` / `page_scroll` offsets that
  move towards their targets with `approach()`.
- **Layout:** `Lay` computes every measurement from a 1920×1080 design scaled by `sc`. Every
  size is multiplied by `sc`.
- **Mouse:** each frame records clickable areas in `hits`; `hit_at` looks them up. `mouse_away`
  hides the highlight when the pointer leaves everything. With keyboard/mouse or touch, the
  footer actions are buttons (`Hit::Foot`).
- **Texture caches:** `arts`, `texts`, `shapes` (string keys that include the size), plus
  `icons`, `store_tex` and the wallpaper `wall`. Field order matters: Rust drops fields in
  declaration order and every texture must be destroyed before `canvas` (`sdl2`'s
  `unsafe_textures` feature).
- **State:** `dirty`, `animating`, `anim_reason`, `focused`, `status` / `status_until`.

`render()` draws according to the time since startup: boot animation (feather, heartbeat and its
sound; `T_LAND`, `T_UI`, `T_DONE`, slowed down by `BOOT_SLOW`), then `draw_home` or the Settings
screen, `draw_topbar` (title, stores, clock, Bluetooth, Wi-Fi, battery, gear) and `draw_footer`
(button glyphs for the controller in use).

### Favorites and the game menu (`ui/game_menu.rs`)

`settings.favorites` holds game ids in the user's order. `set_games` builds the home from it:
with favorites, `recents` (the top area) is the first five favorites and `side_cols` is 2 (a 2×2
grid next to the large card, `side_rect`); the rest go to a "More favorites" row and recently
played games to a "Recent" row (special row keys `ROW_MORE_FAVORITES` / `ROW_RECENT`), ahead of
the platform rows. Without favorites it is the default layout.

X opens `GameMenu` (Play, add/remove favorite, arrange). Arrange mode (`arranging` holds the
original order for cancel) reuses `nav_target`: each move swaps the focused favorite with the one
in that direction (`fav_pos` maps a focus to its position in the order) and rebuilds the home,
keeping the moved game focused. A saves, B restores.

### Adding games from the UI (`ui/file_browser.rs`)

Settings → Library opens `Screen::Browser`: a list of starting places (Desktop, Start menu, Program
Files, Downloads, drives) and then folder contents, showing only folders and launchable files
(`is_launchable`). Picking a file calls `library::custom::add`, rescans and focuses the new entry.
Manual entries can be removed from the game menu (`custom::remove`, matched by `entry_path`).

### Settings (`ui/settings_view.rs`)

Fixed sections (Appearance, Wallpaper, Library, System on Windows, Language, Developer, About). Each section is a list of `Item`;
`adjust(item, ±1)` handles left/right and `activate(item)` handles A/Enter/click. Every change
goes through `apply_settings()`, which saves `settings.json` immediately, switches the language
(clearing the text cache) and redraws.

## Libraries (`library/`)

Every source produces `Game`:

```rust
pub struct Game {
    pub id: String,        // "steam:620", "epic:Dove", "pc:<path>"
    pub name: String,
    pub platform: String,  // label: "Steam", "Epic", "PC", "App"…
    pub launch: Launch,    // Uri(..) or Exec { program, args, workdir }
    pub art: Art,          // optional cover / hero / logo on disk
    pub last_played: i64,  // Unix seconds, 0 = never
}
```

`scan_all()` merges every source below + `games.json`, combines the dates with `state.json` (what
LiteLauncher launched) and sorts by name.

| Source | Where it reads | Filters out |
|--------|----------------|-------------|
| `steam.rs` | `libraryfolders.vdf` → `steamapps/appmanifest_*.acf` with `vdf.rs`; art in `appcache/librarycache` (flat and per-folder layouts) | `StateFlags` without bit 4, redistributables, Proton, Steam Linux Runtime |
| `epic.rs` | `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests\*.item` (Windows only) | DLC (different `MainGameAppName`), `bIsIncompleteInstall` |
| `xbox.rs` | `X:\XboxGames\*\Content\MicrosoftGame.config` on every drive, matched to the package in `HKCU\…\AppModel\Repository\Packages` (Windows only) | folders without a registered package |
| `gog.rs` | `HKLM\SOFTWARE\(WOW6432Node\)GOG.com\Games\<id>` (Windows only) | entries whose `exe` no longer exists |
| `ea.rs` | `Uninstall` registry entries whose `InstallLocation` has `__Installer\installerdata.xml` (Windows only; the EA app's own list is encrypted) | everything without a `<contentID>` |
| `ubisoft.rs` | `HKLM\SOFTWARE\(WOW6432Node\)Ubisoft\Launcher\Installs\<id>\InstallDir` (Windows only); the name is the folder name | missing folders |
| `gfn.rs` | GeForce NOW shortcuts: `*.gfnpc` on the desktops, Start menu `NVIDIA Corporation\Games` (Windows only) | — |
| `heroic.rs` | Heroic's `legendaryConfig/legendary/installed.json`, `gog_store/installed.json` (+ library cache for titles), `nile_config/nile/installed.json`, native or Flatpak config (Linux only) | DLC |
| `custom.rs` | `games.json` (`{"games": [...]}` object or a bare list) | entries without `path` |

`launch()` opens the game and, if that worked, records it in `state.json`. On Windows, Steam
games with a numeric appid use `steam.exe -silent -applaunch <id>` so Steam does not show its
window; everything else goes through `platform::open_uri` or `platform::run_program`.

## Stores (`stores.rs`)

Top bar icons to open or close Steam (Big Picture), Epic Games, the Xbox app, GOG Galaxy, EA app,
Ubisoft Connect, GeForce NOW, Battle.net and Amazon Games (Windows); on Linux only Steam. Each `Store` says how to open
(`Open::Uri`, `Open::Package` with an AUMID, or `Open::Exe` to run its own program),
how to close (`Close::Uri("steam://exit")` or `Close::Kill` of its processes) and which
processes mean it is running. Knowing whether they are running requires listing processes
(`tasklist` / `/proc`), so it happens on a thread (`App::refresh_stores`) with delayed retries.
On Windows the icon is extracted from the installed executable.

In SteamOS Game Mode (`platform::game_mode()`) Linux shows no stores: Steam is the session's
shell, Big Picture does not apply and `steam://exit` would end the whole session.

## Art (`art.rs`, `gfx.rs`)

`App::art()` requests an image with a `"{Kind:?}:{id}:{w}x{h}"` key. If it is neither cached nor
pending, it sends a `Request` to the `Loader`, which on a separate thread decodes the first
readable path, crops it to the exact size (`fill_crop`), rounds the corners, darkens or blurs
depending on the `Kind` (`Cover`, `Feature`, `Side`, `Logo`, `Background`) and returns RGBA. If
there is no art, it generates a fallback with a color derived from the name (`fallback_art`) and
the title is drawn on top. The main thread only uploads the texture to the GPU.

`gfx.rs` holds CPU operations done once per size: SDF rounded rectangles and rings, shadows,
crops, shading, blur, HSV and `parse_hex`.

## Wallpapers (`wallpaper.rs`)

Four built-in wallpapers (embedded with `include_bytes!`, named `builtin:<file>` in
`settings.json`) plus files in `<config folder>/wallpapers`. Still images (PNG, JPG, BMP, WebP)
are scaled down to the screen size. Animated ones (GIF, WebP) are decoded frame by frame on a
thread with a capacity-1 channel: the thread is never more than one frame ahead and the screen is
only redrawn at the animation's pace (`next_wake`). With `accent_sync` the accent color comes
from the image's dominant hue (`accent_from`).

## Status bar (`status.rs`)

Clock (`chrono`, 24 h / 12 h), battery (SDL), network and Bluetooth. The network is a `Link`:
`Ethernet`, `Wifi(bars)`, `WifiDisconnected`, `WifiOff`, `Airplane` or `Unknown` (no icon). A
cable wins over everything, then airplane mode, then the Wi-Fi state (`link_state`).

- Windows: Wi-Fi through the native WLAN API (`WlanEnumInterfaces` + radio state + signal
  quality; no `netsh`, language independent), wired adapters through `GetAdaptersAddresses`
  (Ethernet type, up, with a gateway, virtual adapters skipped by name), airplane mode from
  `HKLM\SYSTEM\CurrentControlSet\Control\RadioManagement\SystemRadioState`, Bluetooth with
  `BluetoothFindFirstRadio`.
- Linux: `/sys/class/net` (physical wired vs wireless interfaces, `operstate`),
  `/sys/class/rfkill` (Wi-Fi off; every radio blocked = airplane mode), `/proc/net/wireless`
  for the signal.

Network and Bluetooth are queried every 10 s on a thread (`spawn_monitor`) that only reports
changes.

## Text (`text.rs`) and languages (`i18n.rs`)

`fontdue` rasterizes with system fonts (Segoe UI / Arial on Windows; Noto Sans / DejaVu Sans on
Linux), overridable with `LITELAUNCHER_FONT` and `LITELAUNCHER_FONT_BOLD`.
UI strings are a `struct Strings` with one constant per language (`EN`, `ES`). The language comes
from `settings.json` or, when automatic, from the system (`LITELAUNCHER_LANG` forces it); any
locale without a translation falls back to English.

## User files

They all live in the same folder (`platform::config_dir_in_use`):

| File | Who writes it | Notes |
|------|---------------|-------|
| `games.json` | the user, `--add`, drag and drop | if it cannot be parsed, `add` refuses to overwrite it |
| `settings.json` | Settings screen | unknown keys are kept when saving |
| `state.json` | `library::launch` | id → last launch time |
| `wallpapers/` | the user | created when first listed |

Location: next to the executable if a `games.json` exists there (portable mode); otherwise
`%APPDATA%\LiteLauncher` on Windows or `$XDG_CONFIG_HOME/litelauncher` (usually
`~/.config/litelauncher`) on Linux. `LITELAUNCHER_CONFIG` points to another `games.json`.

## OS-specific code

OS-dependent code lives in `platform.rs` and in functions with `#[cfg(windows)]` /
`#[cfg(not(windows))]` in `stores.rs`, `status.rs` and `library/`. Each function on one side has
a twin on the other with the same signature. Those used by only one OS carry
`#[cfg_attr(not(windows), allow(dead_code))]` so the Linux build does not warn.

## SteamOS and Game Mode

In Game Mode the screen is managed by gamescope and only shows what Steam launches, so
LiteLauncher is installed as a non-Steam game (no Decky plugin: a process started from a plugin
would not be visible). `platform::game_mode()` recognizes any gamescope session (SteamOS,
Bazzite, ChimeraOS) by `XDG_CURRENT_DESKTOP=gamescope` or `GAMESCOPE_WAYLAND_DISPLAY`;
`LITELAUNCHER_GAMEMODE=1` / `0` forces it. The logic lives in `game_mode_from`, which takes the
variable reader so it can be tested.

There Steam is the session: nothing may close or restart it. Anything that depends on Game Mode
checks `game_mode()` (today only `stores::detect`). Still to be tested on a Deck: how Steam games
launched from the LiteLauncher shortcut behave, and SDL focus events under gamescope.

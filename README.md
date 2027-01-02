# LiteGame

A lightweight full-screen launcher for playing with a controller. It is meant to be the home app
of Xbox mode (Full Screen Experience) on Windows handhelds like the ROG Ally, and it also works
on desktop Linux.

Written in Rust with SDL2.

- Reads game libraries straight from disk and the registry, without opening any launcher.
- Home screen with a **featured card** ("Continue playing"), **recents** and **per-platform rows**,
  using the covers, background art and logos Steam already keeps on your disk.
- **Top bar** with clock, battery, Bluetooth on/off and the network: Ethernet, Wi-Fi signal,
  Wi-Fi without a network, Wi-Fi off or airplane mode; plus shortcuts to your **stores**.
- **Boot animation** with a falling handheld console and its sound (both can be turned off).
- **On-screen buttons that match your controller**: Xbox (A/Y), PlayStation (✕/△), Nintendo (B/X),
  other controllers, or keyboard and mouse (Enter/F5, click and wheel). It switches on its own
  when you use another device.
- **Favorites**: mark games with X → "Add to favorites"; the first is shown large, the next four
  next to it, and you arrange them in the order you want.
- **Wallpapers**: four built-in ones (one animated) or your own images, still or animated.
- Only redraws while something is animating: idle, it uses no CPU.
- While a game has focus it draws nothing and ignores the controller.
- Rescans the library when you come back from a game.
- Language: the system's if there is a translation (currently Spanish); otherwise English.

## Download

GitHub Actions builds **Windows** and **Linux** on every push:

- **Every push to `main`** (or "Run workflow"): **Actions** tab → the run → *Artifacts*.
- **Every `v*` tag**: also creates a **Release** with `LiteGame.exe` and `LiteGame-linux-x64.tar.gz`.
  You can create the tag from the GitHub web UI when drafting a new release, or with:

```bash
git tag v0.1.0
git push origin v0.1.0
```

On Windows it is a single `.exe` with no DLLs (SDL2 is compiled in).
On Linux it uses the system SDL2 (`libsdl2-2.0-0` on Debian/Ubuntu; SteamOS already ships it).

## Controls

| Controller          | Keyboard / mouse       | Action              |
|---------------------|------------------------|---------------------|
| D-pad / left stick  | Arrows / wheel         | Move                |
| A (✕ on PlayStation, B on Nintendo) | Enter / click | Play · change an option |
| B (○ on PlayStation, A on Nintendo) | Esc / Backspace | Back |
| Y (△, X on Nintendo) | F5                    | Rescan              |
| X (□ on PlayStation, Y on Nintendo) | X key / right click | Game menu (play, favorite, arrange) · close the selected store |
| View / Select (− on Nintendo) | Tab | Quick panel |
| Menu / Start (＋ on Nintendo) | Esc on Home · gear ⚙ | Open or close Settings |
| —                   | hover                  | Highlights the card or option as if chosen with the arrows; moving away turns it off |
| —                   | click / tap on the bottom bar | The bottom buttons (Play, Settings…) can be pressed |

On a touch screen, tap a game to open it, drag a row sideways or the page up and down to scroll
(a flick keeps going), and drag up or down in Settings and the file browser to move through them.

## Quick panel

View / Select (Tab on a keyboard, or a tap on the clock and status icons) opens a panel with
volume, audio output, screen brightness, Wi-Fi, Bluetooth, sleep, restart and shut down. Left and right move
the sliders and switch the audio output; A on volume mutes. Restart and shut down ask for a second press. Volume,
the audio output, brightness and the radios work on Windows; on Linux only the power actions do.

Right on Wi-Fi (or a tap outside its switch) lists the networks, on Windows. Saved and open
networks connect right away; others ask for the password with an on-screen keyboard (X
deletes, Y is shift, Start connects, B goes back; a physical keyboard works too). Windows 11
only lists networks with Location turned on.

Right on the Bluetooth row (Windows) lists paired and nearby devices, classic and low energy.
A pairs the selected one (if it shows a code, type it on the device) and, on a paired one,
forgets it after a second press. Y searches again; put the device in pairing mode first.

**Performance mode** (ASUS devices) picks the firmware's Silent, Balanced or Turbo mode and
applies it again when LiteGame starts; "Unchanged" leaves the system's. Armoury Crate, if it
is running, may switch it back.

The panel has three pages (General, Games, System): LB/RB or Page Up/Down change them.

On ASUS handhelds (Windows, full screen) the Command Center button opens the panel, also over a
running game, and the Armoury Crate button brings LiteGame to the front. Over another program the
panel is a window of a second process (`LiteGame --overlay`) that starts with LiteGame and waits
hidden; shown, it stays on top and takes the focus, so that the game stops reading the
controller, and gives it back when it hides. The same button hides it, and so do 15 seconds
without input. Some games read the controller even without the focus, and over a game in
exclusive full screen the focus is left alone. A game in true exclusive full screen may hide it or minimize; if it minimizes, the panel
opens on the launcher instead and the ROG button goes back to the game. Armoury Crate, if
installed, reacts to the same buttons. Button presses, what the panel window did and whether a game was seen
are kept in `buttons.log` next to `games.json`. With **Developer mode** on, the panel has a Debug
page that shows the latest lines and can clear them, so one photo is enough to report a problem.

Without the desktop, LiteGame handles the volume buttons itself, and shows the level for a moment at
the bottom of the screen, also over a game. In console mode, what it closed is
closed again after each game, in case it came back.

With **Close programs games do not need** (Settings, on by default) console mode also closes, at start
and after each game, every program of your session that is not part of Windows, a driver, a store,
an anti-cheat, a game added by hand or LiteGame. That includes things like OneDrive, VPN or
monitoring tools: to save one, put its file name (for example `RTSS.exe`) in `keep.txt` next to
`games.json`. What was closed is listed in `buttons.log`. Services are not touched.

LiteGame starts in console mode when full screen: it closes the Windows desktop, Game Bar, the
touch keyboard, ASUS Command Center and AMD's Radeon Software. Turn it off in Settings.
`scripts/trim-services.ps1` (run once, as administrator; `-Undo` reverts it) also disables
services a handheld used only for games does not need, printing and file sharing among them.

**Game resolution** and **game refresh rate** (Windows) are picked with left and right. They
apply while a game runs and the screen goes back to normal in the launcher, so it stays sharp.
"Native" leaves the screen as it is. The ASUS ROG button goes back to the launcher with the
game still open: its large card says it is running and offers **Resume**. **X** on that card has
**Close game**, which asks the game to close (unsaved progress may be lost); if it stays
open, the same item becomes **Force close**. In exclusive full screen a game minimizes when
the quick panel shows over it, so **Borderless games** (Settings → System, Windows, on
by default) switches Unreal and Unity games to a borderless window before they start. It
learns each game the first time it sees it running, so it takes effect from the next start.
Unreal's `GameUserSettings.ini` is copied to `GameUserSettings.ini.litegame-backup` before the
first change; Unity keeps the choice in the registry. Fallout 3, New Vegas and 4, Oblivion and
Skyrim are switched too, at the game resolution, in their `My Games` settings (copied the same
way); LiteGame takes the frame off their window and, unless the program already has
compatibility options, sets the one to ignore display scaling. Any other game that minimizes
when the panel opens is remembered in `game-windows.json`: the next time the panel leaves it the
focus (so it may keep reading the controller) and, if it still minimizes or was in exclusive full
screen, it gets Alt+Enter once you go back to it and on its next starts.

Some games read the controller even without the focus. **Pause the game while the quick panel is
open** (Settings → System, Windows, off by default) freezes the game started from LiteGame until
the panel closes. Leave it off for online games: a frozen game can be disconnected, and an
anti-cheat may object. Power chooses between sleep,
restart and shut down. On Windows, LiteGame starts afresh (without the boot animation) once a game
closes. **Switch to desktop** brings Explorer back, leaves Windows' Xbox mode if it is on (as Win+F11
does), puts a **LiteGame** shortcut on the desktop and closes LiteGame. The shortcut (or a restart)
goes back to console mode, which closes Explorer and Game Bar; it does not turn Xbox mode on again,
a restart does. If Windows refuses to leave Xbox mode, LiteGame stays open, minimized. With **Start in
console mode** (Settings → System, Windows, on by default) that happens on every full-screen
start. If the desktop is gone and the launcher is closed, press Ctrl+Shift+Esc and run `explorer`.

The panel floats over the right side and shows the time and battery at the top.

The bottom of the panel shows the memory in use, the processor load and the number of
processes. "Save as reference" keeps the current reading (in `metrics.json`), and later
readings show the difference, to check whether a change to the system helped.

## Favorites

Press X on a game (X key or right click with a mouse) to open its menu:

- **Add to favorites / Remove from favorites.**
- **Arrange favorites** (with 2 or more): move the selected favorite with the arrows, A to keep
  the new order, B to cancel.

With favorites, the home screen shows the first one large, the next four in a grid next to it,
the rest in a "More favorites" row, then a "Recent" row and the per-platform rows. Without
favorites it keeps the default layout ("Continue playing" and two recents). The order is saved
in `settings.json` as `favorites` (a list of game ids such as `steam:620`).

## Wallpapers

Four original wallpapers are built in: Aurora (animated), Nebula, Dunes and Waves. You can also
copy images to the `wallpapers` folder (next to `settings.json`; Settings → Wallpaper →
"Open wallpapers folder" opens it) and pick them in Settings with left/right.

- Still: PNG, JPG, BMP and WebP. They are scaled down to the screen size to save memory.
- Animated: GIF and animated WebP. They are decoded frame by frame, the screen is only redrawn at
  the animation's pace, and they pause while you play (when LiteGame is not in the foreground).
- Video (MP4) is not supported: it would need a heavy video decoder. You can convert a video to
  animated WebP, for example: `ffmpeg -i wallpaper.mp4 -vf "fps=24,scale=1280:-1" -loop 0 wallpaper.webp`.
- "Accent color from wallpaper" takes the main hue of the image; picking a color by hand turns it off.

## Missing art

When the library is scanned, games missing their cover or background get their
art from the Steam store (Steam games by their id; the rest only if a game there has **exactly the
same name**) and saves its
art in the `art` folder next to `games.json`. Only the game's name is sent. It needs `curl`
(included in Windows 10/11 and SteamOS). For Epic games, whose name may only be known from
their install folder, a cut or padded name is accepted if it fits a single game, and the images
the Epic launcher has in its own catalog are used when Steam has none. Games that are not on Steam keep the drawn fallback,
and entries with platform `App` are never searched. Delete a game's folder in `art` to search
for it again.

**Choose cover** in a game's menu (X) sets an image of yours (JPG, PNG, WEBP, GIF or BMP) as its
cover, for games that have none or whose art was downloaded. A copy is kept in the game's folder
in `art`, and the downloaded background and logo are removed.

## Steam without a window

On Windows, Steam games are launched with `steam.exe -silent -applaunch <id>`: if Steam was not
running, it starts in the system tray only, with no window or Big Picture. Steam has to keep
running while you play (most games require it).

- **No internet:** if Steam is not running yet and its servers can't be reached, LiteGame adds
  `-offlinemode`, so Steam starts straight in offline mode instead of asking. Offline mode only
  works if this account has signed in on this machine before.
- **Close Steam after playing** (Settings → System, on by default): when you come back from a
  Steam game that LiteGame started Steam for, Steam is closed cleanly to free its memory. It
  is left open if Steam was already running, or if you opened it from the store icon.

## Memory while playing

When a game stays in the foreground for 8 seconds, LiteGame drops its cached covers, text
and wallpaper and asks Windows to take that memory back, so the game gets it. Short visits
elsewhere (the Xbox button's Game Bar, a notification) don't trigger it, so covers don't reload
every time. Everything is reloaded when you return; the library is rescanned in the background.

## Stores

At the top left there are small icons for the installed stores (on Windows: Steam, Epic Games,
the Xbox app, GOG Galaxy, EA app, Ubisoft Connect, GeForce NOW, Battle.net and Amazon Games; on Linux: Steam). Move up from "Continue playing" to reach them:

- **A / Enter / click:** opens the store (Steam in Big Picture mode, comfortable with a controller).
- **X / X key / right click:** closes it. A dot under the icon means the store is running. On
  Windows, the notice Steam shows while it closes is kept behind LiteGame.
- When you come back to LiteGame the library refreshes on its own, so whatever you downloaded shows up.

The icons are taken from the stores installed on your machine. They don't show up in SteamOS
Game Mode (see [Using it on SteamOS](#using-it-on-steamos-steam-deck-game-mode)).

## Settings

From the gear ⚙ next to the clock, the Menu/Start button or Esc:

- **Appearance:** accent color (8 colors or a custom hue bar), boot animation, startup chime, navigation sounds,
  24 h / 12 h clock and store shortcuts on or off.
- **Wallpaper:** a built-in wallpaper, one from the `wallpapers` folder, or the focused game's art
  (default), and whether the accent color comes from the wallpaper.
- **Library:** add a game or app with the file browser.
- **System** (Windows): console mode at start, closing programs games do not need, closing Steam
  after playing and borderless games.
- **Language:** automatic (system language), Spanish or English.
- **Developer:** developer mode.
- **About:** version and config folder.

Changes apply immediately and are saved to `settings.json` (next to `games.json`), which you can
also edit by hand:

```json
{
  "accent": "#5AAAFF",
  "boot_animation": true,
  "boot_sound": true,
  "nav_sounds": true,
  "dev_mode": false,
  "borderless": true,
  "pause_game": false,
  "clock_24h": true,
  "language": "auto",
  "show_stores": true,
  "wallpaper": "builtin:aurora.webp",
  "accent_sync": true,
  "close_steam": true,
  "console_mode": true,
  "auto_clean": true,
  "game_resolution": null,
  "game_refresh": null,
  "performance": null,
  "favorites": ["steam:620", "epic:Dove"]
}
```

`state.json` (same folder) records when you launched each game from LiteGame, so
"Continue playing" also works for Epic and manually added games.

## Platforms

| Platform | Windows | Linux | How it launches |
|----------|---------|-------|-----------------|
| Steam    | registry `HKCU\Software\Valve\Steam` → `libraryfolders.vdf` → `appmanifest_*.acf` | `~/.local/share/Steam`, `~/.steam/steam`, Flatpak | Windows: `steam.exe -silent -applaunch <appid>`; Linux: `steam://rungameid/<appid>` |
| Epic     | `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests\*.item`, plus Epic's `.url` shortcuts on the desktop and Start menu and the newer launcher's `%LOCALAPPDATA%\com.epicgames.eglv2\installations.jsonl` | through Heroic | `com.epicgames.launcher://…?action=launch&silent=true` |
| Xbox / Game Pass | `X:\XboxGames\*\Content\MicrosoftGame.config` on every drive | — | `shell:AppsFolder\<package>!<app>` |
| GOG      | registry `HKLM\SOFTWARE\GOG.com\Games` | through Heroic | the game's executable |
| EA app   | installed programs with `__Installer\installerdata.xml` | — | `origin2://game/launch?offerIds=<id>` |
| Ubisoft  | registry `HKLM\SOFTWARE\Ubisoft\Launcher\Installs` | — | `uplay://launch/<id>/0` |
| GeForce NOW | game shortcuts made by the GeForce NOW app (`.gfnpc` on the desktop, Start menu `NVIDIA Corporation\Games`) | — | the shortcut |
| Heroic (Epic, GOG, Amazon) | — | `~/.config/heroic` or the Flatpak's config | `heroic://launch?appName=<id>&runner=<runner>` |
| Manual   | `games.json` | `games.json` | the given executable or command |

Redistributables, Proton and Steam's Linux runtimes, DLC and incomplete installs are skipped.
Rows follow the order Steam, Xbox, Epic, GOG, EA, Ubisoft, Amazon, GeForce NOW, then the rest.
To list GeForce NOW games, use "Create shortcut" on each game in the GeForce NOW app.
On Linux, Heroic needs its `heroic://` link registered (the Flatpak and AppImage do it).

## Adding games or apps by hand (Moonlight, Cartridges, standalone .exe…)

There are four ways, and all of them write to the same `games.json` file:

1. **From LiteGame:** Settings → Library → "Add a game or app…" opens a file browser you can
   use with the controller. It starts at the usual places (Desktop, Start menu, Program Files,
   Downloads, every drive) and only lists folders and things that can be launched (`.exe`,
   `.lnk`, `.url`, `.bat`, `.cmd`, `.gfnpc`; on Linux AppImages, scripts and executables). A adds
   the selected file, B goes up a folder.
2. **Drag and drop** an `.exe`, shortcut (`.lnk`) or AppImage onto the LiteGame window.
3. **Command line:** `LiteGame.exe --add "D:\Games\MyGame\game.exe" --name "My game"`
4. **Edit `games.json`** by hand (for arguments, working folder or commands like `flatpak`).

Where `games.json` lives (`--config` prints the exact path):

| System   | Path |
|----------|------|
| Windows  | `%APPDATA%\LiteGame\games.json` |
| Linux    | `~/.config/litegame/games.json` |
| Portable | if there is a `games.json` next to the executable, that one is used |

The app used to be called LiteLauncher. If that older folder exists and the new one does not,
it keeps being used, so your settings and games carry over. The executable is now `LiteGame.exe`:
if AnyFSE or a Steam shortcut points to the old one, point it to the new file.

Format (see also `games.example.json`):

```json
{
  "games": [
    { "name": "Moonlight", "path": "C:\\Program Files\\Moonlight Game Streaming\\Moonlight.exe", "platform": "App" },
    { "name": "My game", "path": "D:\\Games\\MyGame\\game.exe", "args": ["-windowed", "-nointro"] },
    { "name": "Emulator", "path": "D:\\Emus\\emu.lnk" },
    { "name": "Cartridges", "path": "flatpak", "args": ["run", "page.kramo.Cartridges"], "platform": "App" },
    { "name": "Moonlight (Linux)", "path": "flatpak", "args": ["run", "com.moonlight_stream.Moonlight"], "platform": "App" }
  ]
}
```

| Field | Required | What it is |
|-------|----------|------------|
| `path` | yes | Executable, shortcut, command on the PATH or URI (`something://…`) |
| `name` | no | Display name (defaults to the file name) |
| `args` | no | List of arguments (`["-a", "with spaces"]`) |
| `workdir` | no | Working folder (defaults to the executable's folder) |
| `platform` | no | Label on the card (default `PC`) |
| `cover` / `hero` / `logo` | no | Your own images (JPG/PNG): vertical cover, wide art and logo |

On Windows, shortcuts (`.lnk`, `.url`), `.bat` files and programs that need administrator rights
are opened through the shell, so the usual UAC prompt appears.
Changes to the file show up when you return to the launcher, or by pressing **Y**. To remove a
game or app you added, press X on it → "Remove from LiteGame" (only the `games.json` entry is
removed, never the program).

## Building locally

```bash
# Linux
sudo apt install libsdl2-dev     # or your distro's equivalent
cargo run --release

# Windows (Visual Studio Build Tools + CMake): SDL2 is built automatically
cargo run --release
```

Useful options while developing:

| Option | What it does |
|--------|--------------|
| `--windowed` | 1280×720 window instead of full screen |
| `--from-desktop` | Close the Windows desktop on start (the desktop shortcut uses it) |
| `--list` | Prints the detected games and exits (on Windows: `LiteGame.exe --list > games.txt`) |
| `--add <path> [--name <name>]` | Adds a game/app to `games.json` |
| `--launch "<name>"` | Opens a game by name and exits (useful for shortcuts) |
| `--config` | Shows where `games.json` is |
| `--demo` | Uses a sample library |
| `--size 1920x1080` | Window of that size |
| `--screenshot file.bmp` | Draws one frame, saves it and exits (`--at <sec>`, `--focus row:0:3`, `--input ps`, `--status`, `--settings 1:0`, `--hover x:y`, `--no-boot`) |

Environment variables: `LITELAUNCHER_TRACE=1` prints why each frame is redrawn;
`LITELAUNCHER_LANG` (e.g. `en-US`, `es-MX`) forces the language;
`LITELAUNCHER_FONT` / `LITELAUNCHER_FONT_BOLD` choose the font; `LITELAUNCHER_CONFIG`
uses another `games.json`; `LITELAUNCHER_GAMEMODE=1` (or `0`) forces SteamOS Game Mode behavior.

## Using it as the Xbox mode home app

1. Install [AnyFSE](https://codeberg.org/ashpynov/AnyFSE).
2. Open AnyFSE from the Start menu → right click → **Configure** → *custom executable* → `LiteGame.exe`.
3. In **Settings → Gaming → Full screen experience**, choose AnyFSE as the home app.

## Using it on SteamOS (Steam Deck, Game Mode)

In Game Mode the screen belongs to Steam: only what Steam launches is shown. That's why
LiteGame is added to Steam as a non-Steam game and opened from the library.

1. Switch to **Desktop Mode**.
2. Download `LiteGame-linux-x64.tar.gz` from the latest
   [Release](https://github.com/jagonmo/lite-launcher/releases) and extract it to a fixed folder,
   for example `~/Applications/LiteGame/`. Make sure it is executable
   (`chmod +x ~/Applications/LiteGame/litegame`).
3. Open Steam → **Games → Add a Non-Steam Game to My Library** → **Browse** → pick
   `litegame` → **Add Selected Programs**.
4. Optional: in the shortcut's properties rename it to "LiteGame" and give it artwork
   (the icons are in the repository's `assets` folder).
5. Go back to **Game Mode** and open it from the library (*Non-Steam* collection).

No launch options are needed: it already opens full screen. If a game is missing,
`litegame --list` in Desktop Mode shows what it detects.

What's different in Game Mode (detected from the gamescope session):

- **No store icons.** Steam already is the home screen, and closing it would end the session.
- Steam counts everything you open from LiteGame as time played in "LiteGame".
- To leave LiteGame use the Steam button → **Exit game**.

Still to be tested on a Steam Deck (let us know how it goes by opening an issue):

- Launching Steam games from LiteGame and coming back to it when they close.
- The library refreshing when you come back from a game.
- Games and apps from `games.json` (for example `flatpak run …`).
- Heroic games (Epic, GOG, Amazon) launched through `heroic://` from inside the shortcut.

## Structure

More detail in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) (how it works) and
[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) (tests, screenshots, CI and releases).

```
src/
  main.rs           window, events, controller/keyboard/mouse and command-line options
  ui.rs             style C home, status bar, navigation and boot animation
  ui/settings_view.rs  Settings screen
  art.rs            loading covers/art on separate threads
  gfx.rs            rounded corners, shadows, crops (on the CPU, once)
  input.rs          detecting Xbox / PlayStation / Nintendo / keyboard
  status.rs         clock, battery, Wi-Fi, Bluetooth
  stores.rs         store shortcuts (open, close, running state, icons)
  wallpaper.rs      built-in and custom wallpapers, animated frames, accent from image
  settings.rs       settings.json
  state.rs          state.json (last played)
  sound.rs          startup chime
  text.rs           text with fontdue (pure Rust)
  i18n.rs           UI strings and system language
  platform.rs       OS-dependent bits (Steam paths, opening URIs, fonts)
  library/
    mod.rs          Game and scan_all()
    vdf.rs          reader for Valve's VDF/ACF format
    steam.rs        Steam
    epic.rs         Epic Games
    xbox.rs         Xbox / Game Pass (XboxGames folders)
    gog.rs  ea.rs  ubisoft.rs  gfn.rs   GOG, EA app, Ubisoft Connect, GeForce NOW (Windows)
    heroic.rs       Heroic Games Launcher: Epic, GOG and Amazon (Linux)
    custom.rs       games/apps added by hand (games.json)
```

## Next steps

Custom covers, renaming and hiding games, library search, and translations in `lang/*.json` files.

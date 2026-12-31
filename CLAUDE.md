# LiteLauncher — guide for Claude

Lightweight full-screen game launcher driven by a controller. It is meant as the "home app" of
Windows' Xbox Full Screen Experience on handhelds (ROG Ally) and also runs on desktop Linux /
SteamOS. Rust 2021 + SDL2, single binary, no async runtime, no GUI framework.

- Repo: `jagonmo/lite-launcher` (GitHub). Default branch `main`.
- Language of the project: **English**. Code comments, doc comments, test names, README, docs,
  commit messages, branch names and PR text are all in English. Keep it that way. The UI
  itself is bilingual (`src/i18n.rs`, English and Spanish).
- User-facing docs: `README.md`. Developer docs: `docs/ARCHITECTURE.md` (how it works) and
  `docs/DEVELOPMENT.md` (build, test, screenshots, release).

## Commands

```bash
cargo run --release -- --windowed          # 1280×720 window instead of full screen
cargo run --release -- --demo --windowed   # fake library, no Steam/Epic needed
cargo run --release -- --list              # print detected games and exit (no window)
cargo test --release                       # what CI runs (then `cargo build --release`)
cargo fmt --check                          # CI checks it (Linux)
cargo clippy --release --all-targets -- -D warnings   # CI checks it on Windows and Linux
```

Headless visual check (renders one frame to a BMP and exits; `*.bmp` is gitignored):

```bash
cargo run --release -- --demo --size 1920x1080 --screenshot out.bmp --at 10 --focus row:0:3 --input ps
```

Other screenshot flags: `--no-boot`, `--status`, `--settings <sec>[:<item>]`,
`--store-running N`, `--hover x:y`, `--menu`, `--arrange [--moves RRD]`, `--browse [folder]`, `--net ethernet|wifi:N|wifi-none|wifi-off|airplane` (+ `--bt on|off`), `--focus feature|side:N|row:R:C|store:N`.
Env vars: `LITELAUNCHER_TRACE=1` (why each frame redraws), `LITELAUNCHER_LANG=en-US|es-MX`,
`LITELAUNCHER_CONFIG=<games.json>` (isolates config — use a temp path when testing so you
don't touch the user's real `games.json`/`settings.json`/`state.json`),
`LITELAUNCHER_FONT` / `LITELAUNCHER_FONT_BOLD`, `LITELAUNCHER_GAMEMODE=1|0` (force SteamOS
Game Mode behavior on or off).

### Platform notes

- **Windows**: SDL2 is compiled in (`bundled` + `static-link`); needs MSVC Build Tools + CMake.
  `.cargo/config.toml` sets `CMAKE_POLICY_VERSION_MINIMUM=3.5` for CMake 4.
- **Linux**: system SDL2 (`libsdl2-dev`). CI builds on `ubuntu-22.04` on purpose (old glibc).
- **SteamOS Game Mode**: LiteLauncher runs as a non-Steam game shortcut (no Decky plugin), since
  gamescope only shows what Steam launches. `platform::game_mode()` detects any gamescope session
  (`XDG_CURRENT_DESKTOP=gamescope` or `GAMESCOPE_WAYLAND_DISPLAY`); there Steam *is* the session,
  so never quit or restart it (`steam://exit`, `steam -shutdown`, killing `steam`) and don't
  open Big Picture. Store icons are hidden in Game Mode for that reason. Still untested on a
  Deck: launching Steam games from inside the shortcut, returning to LiteLauncher, and SDL
  focus events under gamescope (see README "Using it on SteamOS").
- **macOS** is not a target, but the non-Windows code path compiles with Homebrew SDL2
  (`brew install sdl2`; may need `LIBRARY_PATH=$(brew --prefix)/lib`). Steam/Epic scanning,
  Wi-Fi/Bluetooth status and fonts are Linux-oriented there, so use `--demo` and
  `LITELAUNCHER_FONT=/System/Library/Fonts/Supplemental/Arial.ttf` (and `_BOLD` → `Arial Bold.ttf`).
- Windows-only code is behind `#[cfg(windows)]` with a `#[cfg(not(windows))]` twin. When you
  change one side, check the other still compiles; CI is the only place both are built.
  Functions only used on one OS carry `#[cfg_attr(not(windows), allow(dead_code))]`.

## Layout

```
src/main.rs            CLI flags, SDL setup, event loop (`run`), input → App calls, --screenshot
src/ui.rs              `App`: all state, layout (`Lay`), navigation (`Focus`/`Dir`), rendering,
                       texture caches, boot animation, top bar, footer glyphs
src/ui/settings_view.rs  Settings screen (sections, items, accent/hue/toggles, about)
src/ui/game_menu.rs    Per-game menu (X) and favorites: add/remove, arrange mode
src/ui/file_browser.rs Controller-friendly file browser to add games/apps to games.json
src/library/           Game sources: mod.rs (Game, Launch, Art, scan_all, launch),
                       steam.rs, epic.rs, xbox.rs, gog.rs, ea.rs, ubisoft.rs, gfn.rs
                       (Windows), heroic.rs (Linux), custom.rs (games.json), vdf.rs
src/stores.rs          Store shortcuts in the top bar (open/close/running/icon)
src/wallpaper.rs       wallpapers/ folder: static + animated (GIF/WebP), accent from image
src/artfetch.rs        Downloads art for games without it (Steam store search, via curl)
src/art.rs             Background worker threads: decode → crop → round → RGBA
src/gfx.rs             CPU image ops (rounded rects, shadows, blur, HSV, hex parsing)
src/text.rs            fontdue rasterizer with system fonts
src/status.rs          clock, battery, Wi-Fi, Bluetooth (background monitor thread)
src/input.rs           Detect Xbox / PlayStation / Nintendo / generic / keyboard
src/settings.rs        settings.json   ·  src/state.rs  state.json (last played)
src/i18n.rs            `Strings` struct with EN and ES constants
src/platform.rs        Everything OS-specific: Steam roots, launching, config dir, fonts
assets/                PNG icons, icon.ico, heartbeat.wav, wallpapers/ — embedded with include_bytes!
```

## Invariants — don't break these

- **Idle = zero CPU.** The loop only renders when `app.dirty || app.animating`, and sleeps in
  `pump.wait_event_timeout` otherwise. Anything new that animates must set `animating` (and
  `anim_reason`) only while it actually moves; anything with a deadline goes through
  `App::next_wake`. Verify with `LITELAUNCHER_TRACE=1`: at rest there must be no output.
- **Background game = do nothing.** While unfocused (`app.focused == false`) no rendering and
  no input handling; animated wallpapers pause; after `RELEASE_DELAY` (8 s) the texture caches
  are dropped (`release_memory`) and reloaded on return. `FocusGained` triggers `rescan()` and store refresh.
- **Never block the main thread.** Disk-heavy or slow work (image decoding, process listing,
  network status, library scans via `App::rescan`, folder listings in the file browser) runs on threads and reports back over `mpsc` + a `Wake` SDL user event
  (see `waker` in `main.rs`, `art::Loader`, `status::spawn_monitor`, `App::refresh_stores`).
- **Texture lifetime.** `App` fields are ordered so all `Tex` caches drop before `canvas`
  (`unsafe_textures` feature). Add new texture holders *above* `tc`/`canvas`.
- Caches are keyed by strings (`"{Kind:?}:{id}:{w}x{h}"`, text `"{s}|{px}|{bold}|{wrap}"`);
  size is part of the key, so resizing naturally re-requests art.
- **Layout is designed at 1920×1080 and scaled** by `Lay::sc`. Use `* sc` for every size;
  the test `layout_fits_common_screens` guards common resolutions.
- **User files are sacred.** `settings::save_to` merges into the existing JSON to keep unknown
  keys; `custom::add` refuses to overwrite a `games.json` that doesn't parse. Keep both behaviors.
- Config dir: portable mode wins (a `games.json` next to the exe), else `%APPDATA%\LiteLauncher`
  or `$XDG_CONFIG_HOME/litelauncher`. `settings.json`, `state.json` and `wallpapers/` live next
  to whichever `games.json` is in use (`platform::config_dir_in_use`).
- Steam on Windows launches via `steam.exe -silent -applaunch <appid>` (only for numeric u32
  appids); everything else goes through `platform::open_uri` / `run_program`. Child processes
  are reaped on a thread (`spawn_detached`). On Windows, URIs go through `rundll32` and
  `.lnk`/`.url`/`.bat`/`.cmd`/UAC-elevated programs through `cmd /C start` (both helpers with
  `CREATE_NO_WINDOW`); on Linux, URIs and non-executable files go through `xdg-open`.
- Release `.exe` has no console (`windows_subsystem = "windows"`): CLI messages go through
  `notify()`, which also shows a message box.
- Dependencies are deliberately few (`fontdue`, `serde_json` without derive, `image` with a
  trimmed feature set, `chrono` clock only, `sys-locale`). Don't add a crate without a strong reason;
  never add a video decoder (see README on MP4).

## Conventions

- Tests live in `#[cfg(test)] mod tests` at the bottom of each file, named in English
  (`fn mixed_entries()`), and test pure functions (parsers, layout math, color math).
  Code touching SDL or the filesystem is split so the parsing part is testable
  (`parse` vs `load`, `load_from(path)` vs `load()`, `parse_netsh(text)`). File tests write
  under `std::env::temp_dir()` with the PID in the name and clean up.
- New user-visible text: add a field to `i18n::Strings` and fill **both** `EN` and `ES`.
  Templates use a single `{}` filled with `i18n::fill`.
- New setting: field in `Settings` + `Default` + `to_json` + `parse` (with default fallback),
  then an item in `settings_view.rs`, a README "Settings" entry and the JSON example there.
- Commits: English, imperative-ish title describing the user-visible change
  ("Add custom wallpapers (still and animated) and …"), blank line, `- ` bullets explaining
  what and why. One feature branch per PR with a short English name (`wallpapers`, `stores`,
  `steam-silent`), merged into `main` by PR. (Commits before December 2026 are in Spanish.)
- Update `README.md` (English) whenever controls, flags, settings, file formats or platforms change.

## Project skills

`.claude/skills/` has project skills: `litelauncher-dev` (build, run, screenshots, perf check),
`litelauncher-test` (tests the way CI runs them), `litelauncher-extend` (recipes: new game
source, store, setting, string, language) and `litelauncher-pr` (branch, commit, PR, release).

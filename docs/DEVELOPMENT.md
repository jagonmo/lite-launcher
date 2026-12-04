# Development

Building, testing, checking visual changes and releasing. How the code is put together:
[ARCHITECTURE.md](ARCHITECTURE.md).

## Requirements

| System | What to install |
|--------|-----------------|
| Windows | Stable Rust (MSVC), Visual Studio Build Tools and CMake. SDL2 is built automatically (`bundled` feature). |
| Linux | Stable Rust and `libsdl2-dev` (or your distro's equivalent). |
| macOS | Not a supported platform, but the non-Windows path compiles with `brew install sdl2`. Use `--demo` and a system font (see below). |

Minimum Rust version: 1.75 (`rust-version` in `Cargo.toml`).

`.cargo/config.toml` sets `CMAKE_POLICY_VERSION_MINIMUM=3.5` because the SDL2 bundled with
`sdl2-sys` declares an old `cmake_minimum_required` that CMake 4 no longer accepts.

## Build and run

```bash
cargo run --release -- --windowed            # 1280×720 window
cargo run --release -- --demo --windowed     # sample library
cargo run --release -- --list                # detected games, no window
```

In debug mode on Windows the `.exe` keeps its console (useful to see `eprintln!`); in release it
has no console and command-line option messages appear in a message box.

To avoid touching your real config while testing:

```bash
LITELAUNCHER_CONFIG=/tmp/ll/games.json cargo run --release -- --windowed
```

`settings.json`, `state.json` and `wallpapers/` are created next to that `games.json`.

On macOS:

```bash
brew install sdl2
LITELAUNCHER_FONT="/System/Library/Fonts/Supplemental/Arial.ttf" \
LITELAUNCHER_FONT_BOLD="/System/Library/Fonts/Supplemental/Arial Bold.ttf" \
cargo run --release -- --demo --windowed
```

If the linker cannot find SDL2, add `LIBRARY_PATH="$(brew --prefix)/lib"`.

## Tests

```bash
cargo test --release     # the same thing CI runs on Windows and Linux
```

- Tests live at the bottom of each file in `#[cfg(test)] mod tests`, with English names
  (`fn mixed_entries()`).
- They test pure functions: readers (`vdf`, Epic manifests, `games.json`, `settings.json`,
  `netsh`, `/proc/net/wireless`, `tasklist`, WAV), layout and color math. Code that touches SDL
  or the system is split so the part that interprets data can be tested alone (`parse` / `load`,
  `load_from(path)` / `load()`).
- If a test writes files, it does so under `std::env::temp_dir()` with the PID in the name and
  removes the folder at the end (see `library/custom.rs`).
- The Linux build does not see `#[cfg(windows)]` code: a change there is only compiled in CI.
- To see SteamOS Game Mode behavior without a Deck:
  `LITELAUNCHER_GAMEMODE=1 cargo run --release -- --windowed` (no store icons).

Before pushing a change, run what CI checks:

```bash
cargo fmt --check
cargo clippy --release --all-targets -- -D warnings
```

## Checking visual changes without a screen

`--screenshot` draws one frame, saves it as a BMP and exits. Combine it with `--demo` to always
get the same library:

```bash
cargo run --release -- --demo --size 1920x1080 --screenshot home.bmp
cargo run --release -- --demo --size 1280x800 --screenshot row.bmp --focus row:1:4 --input ps
cargo run --release -- --demo --screenshot settings.bmp --settings 0:1
cargo run --release -- --demo --screenshot boot.bmp --at 1.2
```

| Option | What it does |
|--------|--------------|
| `--at <sec>` | Time since startup (default 10: the boot animation has finished) |
| `--no-boot` | As if the boot animation were turned off |
| `--focus feature\|side:N\|row:R:C\|store:N` | Reaches that focus by navigating, as in real use |
| `--input xbox\|ps\|nintendo\|generic\|keyboard` | Button glyphs (default Xbox) |
| `--settings <section>[:<option>]` | Opens Settings at that section and option |
| `--status` | Shows a sample status message |
| `--store-running N` | Shows store N as running |
| `--hover x:y` | Simulates the mouse pointer at that position |
| `--menu` | Opens the game menu of the focused card |
| `--browse [folder]` | The add-a-game file browser, at the starting places or inside a folder |
| `--arrange [--moves RRD]` | Arrange-favorites mode, optionally moving the focused favorite (L/R/U/D) |
| `--net ethernet\|wifi:N\|wifi-none\|wifi-off\|airplane` | Fixed network icon (with `--bt on\|off`) |
| `--size WxH` | Window size (also implies windowed mode) |

`*.bmp` files are in `.gitignore`. Check at least 1920×1080 and 1280×800 (ROG Ally / Steam Deck).

## Idle usage

With the app at rest, no frame should be drawn:

```bash
LITELAUNCHER_TRACE=1 cargo run --release -- --demo --windowed
```

After the boot animation and scrolling, nothing should be printed except one line per minute
(clock), or one per frame of an animated wallpaper. If something new animates, it must set
`animating = true` and an `anim_reason` only while it moves; if it needs to wake up at a specific
time, it must go through `App::next_wake`.

## Continuous integration and releases

`.github/workflows/build.yml` runs on every push to `main`, on every PR and manually:

1. `cargo test --release` and `cargo build --release` on `windows-latest` and `ubuntu-22.04`
   (old glibc so the binary runs on more distros, including SteamOS).
2. Uploads the `LiteLauncher-windows-x64` (`LiteLauncher.exe`) and `LiteLauncher-linux-x64`
   (`LiteLauncher-linux-x64.tar.gz`) artifacts.
3. On a `v*` tag it also publishes a Release with those files and generated notes.

To publish a version, create a `v*` tag on `main` (from the GitHub web UI when drafting a release,
or with the commands below). When CI builds a tag it passes it as `LITELAUNCHER_VERSION`, so
Settings → About shows exactly the Release's tag; other builds show `version` from `Cargo.toml`,
which should be bumped now and then to stay close.

CI also runs `cargo fmt --check` (Linux) and `cargo clippy --all-targets -- -D warnings` (both
OSes), so run them locally before pushing.

```bash
git tag v0.2.0
git push origin v0.2.0
```

## Workflow

- One branch per feature with a short English name (`wallpapers`, `stores`, `steam-silent`) and
  a PR into `main`.
- Commit messages in English: a title describing the user-visible change, a blank line and
  `- ` bullets with the what and the why.
- If controls, options, settings, file formats or platforms change, update the
  [README](../README.md) in the same PR.

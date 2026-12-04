---
name: litelauncher-dev
description: Build, run and visually check LiteLauncher (Rust + SDL2 controller launcher). Covers cargo run flags, the headless --screenshot mode with --demo for repeatable frames, isolating config with LITELAUNCHER_CONFIG, checking idle CPU with LITELAUNCHER_TRACE, and building on Linux, Windows or macOS. Use in the lite-launcher repo when asked to run or start the app, check a UI change, take screenshots or before/after shots, debug rendering or performance, or when the build fails locally.
---

# Run and look at LiteLauncher

Background: `CLAUDE.md` (invariants) and `docs/DEVELOPMENT.md` (full flag table).

## 1. Build

```bash
cargo build --release
```

- **Linux**: needs `libsdl2-dev`.
- **Windows**: SDL2 is bundled; needs MSVC Build Tools + CMake.
- **macOS** (not a target, but the non-Windows path compiles): `brew install sdl2`; if linking
  fails, prefix with `LIBRARY_PATH="$(brew --prefix)/lib"`. There are no Linux font paths, so
  always set:
  ```bash
  export LITELAUNCHER_FONT="/System/Library/Fonts/Supplemental/Arial.ttf"
  export LITELAUNCHER_FONT_BOLD="/System/Library/Fonts/Supplemental/Arial Bold.ttf"
  ```
- If cargo can't download crates, check `env | grep -i proxy` and `~/.cargo/config.toml` for a
  proxy that isn't reachable from here; tell the user rather than editing their global config.

## 2. Isolate the config

Never run against the user's real `games.json` / `settings.json` / `state.json`. Point
`LITELAUNCHER_CONFIG` at a scratch path; the other files are created next to it:

```bash
export LITELAUNCHER_CONFIG="$SCRATCH/ll/games.json"
```

`--demo` replaces the library with 11 fake games (Steam/Epic/App, some "recently played"), so
frames are the same on every machine. Use it for anything visual.

## 3. Take screenshots (preferred way to check UI)

`--screenshot` navigates to a focus, waits for art and scroll animations, writes one BMP, exits.
`--size` implies windowed. `--at 10` (default) is after the boot animation.

```bash
B=target/release/litelauncher
$B --demo --size 1920x1080 --screenshot "$SCRATCH/home.bmp"
$B --demo --size 1280x800  --screenshot "$SCRATCH/row.bmp" --focus row:1:4 --input ps
$B --demo --size 1920x1080 --screenshot "$SCRATCH/settings.bmp" --settings 1:0
$B --demo --size 1920x1080 --screenshot "$SCRATCH/boot.bmp" --at 1.2
$B --demo --size 1920x1080 --screenshot "$SCRATCH/store.bmp" --focus store:0 --store-running 0
$B --demo --size 1920x1080 --screenshot "$SCRATCH/hover.bmp" --hover 400:300
```

- `--focus feature | side:N | row:R:C | store:N`
- `--input xbox | ps | nintendo | generic | keyboard` (footer glyphs)
- `--settings <section>[:<item>]` — sections 0 Appearance, 1 Wallpaper, 2 Language, 3 About
- `--status`, `--no-boot`, `--store-running N`, `--hover x:y`
- `LITELAUNCHER_LANG=en-US` or `es-MX` to pick the UI language.

Convert to PNG to view or attach (`sips -s format png a.bmp --out a.png` on macOS,
`convert a.bmp a.png` with ImageMagick) and open it with the Read tool. Check at least
1920×1080 and 1280×800 (handheld). For before/after, build `main` into a separate target dir
(`git worktree` or `CARGO_TARGET_DIR`) and shoot both with identical flags.

Store icons only exist when a store is installed (Steam on Linux; Steam/Epic/Xbox on Windows);
`--focus store:N` does nothing without them.

## 4. Interactive run

```bash
cargo run --release -- --demo --windowed
```

Keyboard: arrows move, Enter = A, Esc/Backspace = B (Esc on Home opens Settings), F5 = Y
(rescan), X = close store, mouse hover/click/wheel work too.

## 5. Idle-CPU check (do this for any change that animates)

```bash
LITELAUNCHER_TRACE=1 cargo run --release -- --demo --windowed
```

Each redraw prints `render t=… dirty=… animating=… why=…`. After boot and scrolling settle,
output must stop (one line per minute for the clock is expected). Continuous lines mean
something leaves `animating` on — fix it before shipping.

## 6. Other non-window commands

`--list` (detected games), `--config` (path of games.json), `--add <path> [--name N]`,
`--launch "<name>"`. With `LITELAUNCHER_CONFIG` set these are safe to try.

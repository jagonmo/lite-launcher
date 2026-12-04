---
name: litelauncher-test
description: Run and write tests for LiteLauncher the way CI does (cargo test --release on Windows and Linux). Covers where tests live, the Spanish naming style, splitting parsing from I/O so it is testable, temp-dir file tests, and the cfg(windows) blind spot. Use in the lite-launcher repo when running tests, adding tests for a change, checking a change before commit or PR, or when the GitHub Actions Build workflow fails.
---

# Test LiteLauncher

## Run

```bash
cargo test --release                 # exactly what CI runs, then `cargo build --release`
cargo test --release vdf              # filter by test/module name
cargo test --release -- --nocapture   # see println!/eprintln!
```

Also before a PR: `cargo fmt` (the code is rustfmt-formatted) and `cargo clippy --release`
(not enforced by CI; don't introduce new warnings).

Tests link SDL2, so the build prerequisites in `litelauncher-dev` apply (libsdl2-dev on Linux,
`brew install sdl2` on macOS).

## Where tests live and how they look

- Bottom of each source file: `#[cfg(test)] mod tests { use super::*; … }`
  (`library/mod.rs` uses `mod launch_tests`).
- Names and comments in **Spanish**, describing behavior: `entradas_variadas`,
  `lista_directa_y_json_invalido`, `detecta_variantes_y_respaldo`, `tiempo_relativo`.
- Test **pure functions**. Existing examples to copy:
  - parsers: `library/vdf.rs`, `library/epic.rs::parse_manifest`, `library/custom.rs::parse`,
    `settings.rs::parse`, `status.rs::parse_netsh` / `parse_proc_wireless`,
    `stores.rs::parse_tasklist`, `sound.rs::parse_wav`
  - math/layout: `ui.rs` (`Lay` fits common resolutions, `approach` converges),
    `gfx.rs`, `wallpaper.rs::accent_from`, `ui/settings_view.rs::nearest_preset`
- When new code reads the OS (files, registry, processes, SDL), split it: a pure
  `parse(text)` / `*_from(path)` that tests call, and a thin wrapper that does the I/O.
  Don't write tests that need a window, a controller, Steam installed or network.

## File-writing tests

Use a unique temp dir and clean up — see `library/custom.rs::agregar_crea_archivo_y_no_duplica`:

```rust
let dir = std::env::temp_dir().join(format!("ll_<algo>_test_{}", std::process::id()));
let _ = fs::remove_dir_all(&dir);
// … use dir.join("games.json") with the *_from / *_to variants …
let _ = fs::remove_dir_all(&dir);
```

Never call `platform::config_file()`, `settings::load()` / `save()` or
`state::record_played()` in tests: they touch the real user config.

## The cfg(windows) blind spot

On Linux/macOS, `#[cfg(windows)]` code is not compiled at all, and vice versa. If you changed
code on one side:

- Make the matching `#[cfg(not(windows))]` function keep the same signature.
- Keep parsing OS-neutral so it's tested everywhere (e.g. `parse_tasklist` is tested on Linux
  even though only Windows calls it; it carries `#[cfg_attr(not(windows), allow(dead_code))]`).
- Optionally `rustup target add x86_64-pc-windows-msvc && cargo check --target x86_64-pc-windows-msvc`
  catches some errors, but the bundled SDL2 build usually fails off-Windows; CI is the source of truth.

## When CI fails

Workflow `.github/workflows/build.yml`, job `build` (matrix `windows-latest`, `ubuntu-22.04`).

```bash
gh run list --repo jagonmo/lite-launcher --limit 5
gh run view <run-id> --repo jagonmo/lite-launcher --log-failed
```

Typical causes: Windows-only code that doesn't compile, `dead_code` warnings on the other OS
(they don't fail the build but should be silenced with `cfg_attr`), a test that depends on the
local machine (paths, locale, installed fonts).

---
name: litelauncher-extend
description: Step-by-step recipes for the common feature changes in LiteLauncher - add a game library source (e.g. Heroic, GOG, Lutris), a store shortcut, a user setting in settings.json and the Settings screen, a UI string, a new UI language, a controller type, or an animation - without breaking idle-CPU, threading and cross-OS rules. Use in the lite-launcher repo when implementing a feature, adding a platform/launcher/store, a setting, text or translation.
---

# Extending LiteLauncher

Read `CLAUDE.md` "Invariants" first. Every recipe ends with: tests (`litelauncher-test`),
a screenshot check (`litelauncher-dev`), and a `README.md` update in English.

## A new game library source (Heroic, GOG Galaxy, Lutris, itch…)

1. Create `src/library/<source>.rs` with a module doc comment (English) saying where it reads.
2. Split it:
   - `pub fn parse_…(text: &str) -> Option<Game>` (or `Vec<Game>`) — pure, tested.
   - `pub fn scan() -> Vec<Game>` — finds files and calls the parser. Return `Vec::new()` on
     any error; never panic, never block on network, never start the other launcher.
3. Fill `Game`:
   - `id`: stable and prefixed, `"<fuente>:<id nativo>"` — `state.json` and focus restore key on it.
   - `platform`: the label shown and the row it goes in (rows are grouped by this string).
   - `launch`: `Launch::Uri(..)` for protocol handlers, `Launch::Exec { program, args, workdir }`
     otherwise. Silent/no-window launch options are preferred (see Steam `-silent`, Epic `silent=true`).
   - `art`: paths of cover (vertical 2:3), hero (wide) and logo (transparent PNG) already on disk;
     leave `None` if absent — a fallback is generated.
   - `last_played`: Unix seconds if the source records it, else 0.
   - Skip DLC, tools/runtimes and incomplete installs.
4. OS-specific paths: add a helper in `platform.rs` (like `steam_roots`) with both
   `#[cfg(windows)]` and `#[cfg(not(windows))]` versions; if one side is empty, return `Vec::new()`
   and mark parser-only items `#[cfg_attr(not(windows), allow(dead_code))]` (see `epic.rs`).
5. Register: `pub mod <source>;` in `library/mod.rs` and `all.extend(<source>::scan());` in `scan_all()`.
6. If the platform label is new, check `ui.rs::platform_label` and row ordering.
7. Tests with real-looking sample manifests inline (`r#"…"#`), including a DLC/incomplete case.
8. README: the "Platforms" table (Windows / Linux / How it launches) and the ignored-items sentence.

## A store shortcut (top bar icon)

In `stores.rs`, add a `Store { id, name, exe, open, close, procs }` to the `detect()` for each OS
where it exists. Detection must be cheap (file/dir existence only). `procs[0]` decides "running".
Prefer `Close::Uri` if the store has a clean-exit URI, else `Close::Kill`. In SteamOS Game Mode
(`platform::game_mode()`) Linux returns no stores; keep anything that could quit or restart
Steam out of that path. Icons are pulled from
`exe` on Windows; elsewhere the initial letter is drawn. Update README "Tiendas".

## A user setting

1. `settings.rs`: field on `Settings` with an English doc comment, value in `Default`,
   key in `to_json`, and in `parse` read it with a fallback to the default
   (missing/invalid keys must never fail). Add a case to the tests there.
2. `i18n.rs`: label string(s) — see below.
3. `ui/settings_view.rs`: new `Item` variant; put it in `items(sec)`; handle it in `adjust`
   (left/right), `activate` (A/Enter/click) and the drawing code (`draw_toggle` for booleans);
   give it a height in `item_h` if not standard. All changes go through `apply_settings()`.
4. Use the setting where needed; if it changes what's drawn, set `self.dirty = true`.
5. README "Settings": bullet + the `settings.json` example block.
6. Screenshot: `--settings <sec>:<item>`.

## A UI string

Add a `pub <name>: &'static str` field to `i18n::Strings` and fill it in **both** `EN` and `ES`
(the compiler enforces this). For a value inside, use a single `{}` and `i18n::fill(s.x, value)`.
Keep strings short: they're drawn at TV distance on 7" screens. Text textures are cached by
content, so nothing else is needed; language switches clear the cache.

## A new UI language

1. `i18n.rs`: variant in `Lang`, a new `const XX: Strings`, arms in `strings()` and
   `from_locale()` (match `"xx"`, `"xx-…"`, `"xx_…"` — keep the `"est"` ≠ `"es"` style guard),
   and `ago()` (relative time, with plurals).
2. `settings.rs`: variant in `LangPref` with `code()` / `from_code()`; `i18n::resolve`.
3. `ui/settings_view.rs`: `Item::Lang(LangPref::Xx)` in section 2's `items()`.
4. Tests in `i18n.rs` (`detecta_variantes_y_respaldo`, `tiempo_relativo`).
5. Check the default fonts cover the script (Segoe UI / Noto Sans / DejaVu Sans).
6. README: "Idioma" mentions.

## A controller type / button glyphs

`input.rs`: `InputKind` variant, `from_type` (SDL controller type) and `from_name` fallback,
plus tests. `ui.rs`: `glyph_label` / `glyph` for each `Btn`. `main.rs`: `--input` option for
screenshots. README "Controles" table.

## Anything that animates or waits

- Set `self.animating = true` and `self.anim_reason = "<what>"` only while it moves; use
  `approach()` for eased values.
- Timed wakeups go through `App::next_wake()`; work on other threads reports back via a
  channel and calls the `wake` closure (see `refresh_stores`, `art::Loader`).
- Do nothing while `!self.focused`.
- Verify with `LITELAUNCHER_TRACE=1` that output stops at rest.

## Things not to do

- No new heavy dependencies (no video decoders, async runtimes, GUI toolkits, serde derive).
- No blocking I/O or process spawning on the main thread during render/input.
- No sizes without `* sc`; no textures stored outside `App`'s fields above `tc`/`canvas`.
- Don't overwrite user JSON destructively: merge (`settings::save_to`) or refuse (`custom::add`).

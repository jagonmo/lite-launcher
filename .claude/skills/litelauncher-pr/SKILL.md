---
name: litelauncher-pr
description: Branch, commit, open pull requests and cut releases for LiteLauncher the way this project does - English branch names, English commit messages with bullet bodies, one feature per PR into main on jagonmo/lite-launcher, README kept in sync, screenshots in the PR, and v* tags that trigger the GitHub Release. Use in the lite-launcher repo when starting a feature, committing, pushing, creating or updating a PR, checking CI on a PR, or publishing a new version.
---

# Branches, commits, PRs and releases

Remote: `origin` = `https://github.com/jagonmo/lite-launcher`. Default branch `main`.
Only commit, push, open PRs or tag when the user asks.

## Branch

One feature per branch, from an up-to-date `main`, short English kebab-case name describing
the feature (e.g. `wallpapers`, `stores`, `steam-silent`, `english`; older branches have Spanish
names):

```bash
git switch main && git pull --ff-only
git switch -c <name>
```

## Before committing

- `cargo fmt`, `cargo test --release` (see `litelauncher-test`).
- README.md (English) updated if controls, CLI flags, settings, file formats, platforms or
  stores changed. `docs/ARCHITECTURE.md` if the structure changed; `CLAUDE.md` if an
  invariant or command changed.
- No `*.bmp`, `target/`, or user config files staged.

## Commit message (English)

```
<Title: the user-visible change, no trailing period>

- What changes and why, in bullets wrapped at ~72 columns.
- Implementation details that matter (threads, power usage, compatibility).
- Behaviors that are kept, or special cases.
```

Short single-purpose commits may use one paragraph instead of bullets. Examples:

- `Add custom wallpapers (still and animated) and turn off hover highlight when the mouse leaves`
- `Launch Steam games without opening its window on Windows`
- `Translate code comments, docs and tooling text to English`

Commits before December 2026 are in Spanish; leave history as is.

End with the attribution trailer(s) the session requires.

## Pull request

```bash
git push -u origin <name>
gh pr create --repo jagonmo/lite-launcher --base main --title "<same title>" --body-file <file>
```

Body (English):

```markdown
## What changes
- …

## How to test
- `cargo run --release -- --demo --windowed` and …
- Steps with controller / keyboard.

## Screenshots
<before / after at 1920×1080 and 1280×800, from litelauncher-dev --screenshot>

## Notes
- Windows / Linux: what was tested on each (and what only CI compiled).
```

Screenshots: convert BMP → PNG; attach them by dragging into the PR on GitHub, or ask the user
how they want them hosted. Don't commit them to the repo.

After creating: check the `Build` workflow on both OSes
(`gh pr checks <n> --repo jagonmo/lite-launcher`). The `cfg(windows)` code is only compiled there.
Never merge the PR yourself.

## Release

1. Bump `version` in `Cargo.toml` (shown in Settings → About via `CARGO_PKG_VERSION`) in a PR;
   `Cargo.lock` updates on build — commit it too.
2. After it's merged to `main`:
   ```bash
   git switch main && git pull --ff-only
   git tag v<x.y.z>
   git push origin v<x.y.z>
   ```
3. CI builds both OSes and the `release` job publishes `LiteLauncher.exe` and
   `LiteLauncher-linux-x64.tar.gz` with generated notes. Pushing a tag is public and
   outward-facing: confirm the version with the user first.

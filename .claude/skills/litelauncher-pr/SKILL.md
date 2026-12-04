---
name: litelauncher-pr
description: Branch, commit, open pull requests and cut releases for LiteLauncher the way this project does - Spanish branch names, Spanish commit messages with bullet bodies, one feature per PR into main on jagonmo/lite-launcher, README kept in sync, screenshots in the PR, and v* tags that trigger the GitHub Release. Use in the lite-launcher repo when starting a feature, committing, pushing, creating or updating a PR, checking CI on a PR, or publishing a new version.
---

# Branches, commits, PRs and releases

Remote: `origin` = `https://github.com/jagonmo/lite-launcher`. Default branch `main`.
Only commit, push, open PRs or tag when the user asks.

## Branch

One feature per branch, from an up-to-date `main`, short Spanish kebab-case name describing
the feature (history: `juegos-manuales`, `estetica`, `ajustes`, `tiendas`, `steam-silencioso`,
`fondos`):

```bash
git switch main && git pull --ff-only
git switch -c <nombre>
```

## Before committing

- `cargo fmt`, `cargo test --release` (see `litelauncher-test`).
- README.md (Spanish) updated if controls, CLI flags, settings, file formats, platforms or
  stores changed. `docs/ARQUITECTURA.md` if the structure changed; `CLAUDE.md` if an
  invariant or command changed.
- No `*.bmp`, `target/`, or user config files staged.

## Commit message (Spanish)

```
<Título: el cambio visible para el usuario, sin punto final>

- Qué cambia y por qué, en viñetas envueltas a ~72 columnas.
- Detalles de implementación que importan (hilos, consumo, compatibilidad).
- Comportamientos que se mantienen o casos especiales.
```

Short single-purpose commits may use one paragraph instead of bullets. Real examples:

- `Fondos de pantalla propios (fijos y animados) y resaltado que se apaga al quitar el ratón`
- `Lanzar juegos de Steam sin abrir su ventana en Windows`
- `Accesos a tiendas en la barra superior y animación de inicio más pausada`

End with the attribution trailer(s) the session requires.

## Pull request

```bash
git push -u origin <nombre>
gh pr create --repo jagonmo/lite-launcher --base main --title "<mismo título>" --body-file <archivo>
```

Body (Spanish):

```markdown
## Qué cambia
- …

## Cómo probarlo
- `cargo run --release -- --demo --windowed` y …
- Pasos con control / teclado.

## Capturas
<antes / después a 1920×1080 y 1280×800, from litelauncher-dev --screenshot>

## Notas
- Windows / Linux: qué se probó en cada uno (y qué solo compiló CI).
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

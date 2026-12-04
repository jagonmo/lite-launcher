# Desarrollo

Compilar, probar, revisar cambios visuales y publicar. Cómo está armado el código:
[ARQUITECTURA.md](ARQUITECTURA.md).

## Requisitos

| Sistema | Qué instalar |
|---------|--------------|
| Windows | Rust estable (MSVC), Visual Studio Build Tools y CMake. SDL2 se compila solo (feature `bundled`). |
| Linux | Rust estable y `libsdl2-dev` (o el equivalente de tu distro). |
| macOS | No es una plataforma soportada, pero la rama no-Windows compila con `brew install sdl2`. Usa `--demo` y una fuente del sistema (ver abajo). |

Versión mínima de Rust: 1.75 (`rust-version` en `Cargo.toml`).

`.cargo/config.toml` fija `CMAKE_POLICY_VERSION_MINIMUM=3.5` porque el SDL2 que trae
`sdl2-sys` declara un `cmake_minimum_required` antiguo que CMake 4 ya no acepta.

## Compilar y ejecutar

```bash
cargo run --release -- --windowed            # ventana de 1280×720
cargo run --release -- --demo --windowed     # biblioteca de ejemplo
cargo run --release -- --list                # juegos detectados, sin ventana
```

En modo debug en Windows el `.exe` conserva la consola (útil para ver `eprintln!`); en release
no tiene consola y los mensajes de las opciones de línea de comandos salen en una ventana.

Para no tocar tu configuración real mientras pruebas:

```bash
LITELAUNCHER_CONFIG=/tmp/ll/games.json cargo run --release -- --windowed
```

`settings.json`, `state.json` y `wallpapers/` se crean junto a ese `games.json`.

En macOS:

```bash
brew install sdl2
LITELAUNCHER_FONT="/System/Library/Fonts/Supplemental/Arial.ttf" \
LITELAUNCHER_FONT_BOLD="/System/Library/Fonts/Supplemental/Arial Bold.ttf" \
cargo run --release -- --demo --windowed
```

Si el enlazador no encuentra SDL2, agrega `LIBRARY_PATH="$(brew --prefix)/lib"`.

## Pruebas

```bash
cargo test --release     # lo mismo que corre CI en Windows y Linux
```

- Las pruebas viven al final de cada archivo en `#[cfg(test)] mod tests`, con nombres en
  español (`fn entradas_variadas()`).
- Se prueban funciones puras: lectores (`vdf`, manifests de Epic, `games.json`,
  `settings.json`, `netsh`, `/proc/net/wireless`, `tasklist`, WAV), cálculos de disposición
  y de color. Lo que toca SDL o el sistema se separa para que la parte que interpreta datos se
  pueda probar sola (`parse` / `load`, `load_from(ruta)` / `load()`).
- Si una prueba escribe archivos, que sea en `std::env::temp_dir()` con el PID en el nombre,
  y que borre la carpeta al terminar (ver `library/custom.rs`).
- La compilación de Linux no ve el código `#[cfg(windows)]`: un cambio ahí solo se compila en CI.
- Para ver el comportamiento del Modo Juego de SteamOS fuera de un Deck:
  `LITELAUNCHER_GAMEMODE=1 cargo run --release -- --windowed` (sin íconos de tiendas).

Antes de subir un cambio conviene además:

```bash
cargo fmt
cargo clippy --release
```

## Revisar cambios visuales sin pantalla

`--screenshot` dibuja un cuadro, lo guarda como BMP y sale. Combínalo con `--demo` para tener
siempre la misma biblioteca:

```bash
cargo run --release -- --demo --size 1920x1080 --screenshot inicio.bmp
cargo run --release -- --demo --size 1280x800 --screenshot fila.bmp --focus row:1:4 --input ps
cargo run --release -- --demo --screenshot ajustes.bmp --settings 0:1
cargo run --release -- --demo --screenshot arranque.bmp --at 1.2
```

| Opción | Qué hace |
|--------|----------|
| `--at <seg>` | Momento desde el arranque (por defecto 10: ya terminó la animación de inicio) |
| `--no-boot` | Como si la animación de inicio estuviera desactivada |
| `--focus feature\|side:N\|row:R:C\|store:N` | Llega a ese foco navegando, como en uso real |
| `--input xbox\|ps\|nintendo\|generic\|keyboard` | Glifos de los botones (por defecto Xbox) |
| `--settings <sección>[:<opción>]` | Abre Ajustes en esa sección y opción |
| `--status` | Muestra un mensaje de estado de ejemplo |
| `--store-running N` | Muestra la tienda N como abierta |
| `--hover x:y` | Simula el puntero del ratón en esa posición |
| `--size WxH` | Tamaño de la ventana (también implica modo ventana) |

Los `*.bmp` están en `.gitignore`. Revisa al menos 1920×1080 y 1280×800 (ROG Ally / Steam Deck).

## Consumo en reposo

Con la app quieta no debe dibujarse ningún cuadro:

```bash
LITELAUNCHER_TRACE=1 cargo run --release -- --demo --windowed
```

Tras la animación de inicio y los desplazamientos no debe imprimirse nada salvo una línea por
minuto (reloj). Si algo nuevo anima, debe poner `animating = true` y un `anim_reason` solo
mientras se mueve; si necesita despertar a una hora concreta, debe pasar por `App::next_wake`.

## Integración continua y versiones

`.github/workflows/build.yml` corre en cada push a `main`, en cada PR y a mano:

1. `cargo test --release` y `cargo build --release` en `windows-latest` y `ubuntu-22.04`
   (glibc antigua para que el binario corra en más distros, incluido SteamOS).
2. Sube los artefactos `LiteLauncher-windows-x64` (`LiteLauncher.exe`) y
   `LiteLauncher-linux-x64` (`LiteLauncher-linux-x64.tar.gz`).
3. En un tag `v*` además publica un Release con esos archivos y notas generadas.

Para publicar una versión: sube `version` en `Cargo.toml` (se muestra en Ajustes → Acerca de),
haz merge a `main` y luego:

```bash
git tag v0.2.0
git push origin v0.2.0
```

## Flujo de trabajo

- Una rama por función con nombre corto en español (`fondos`, `tiendas`, `steam-silencioso`) y
  un PR hacia `main`.
- Mensajes de commit en español: título que describe el cambio visible para el usuario, línea
  en blanco y viñetas `- ` con el qué y el porqué.
- Si cambian controles, opciones, ajustes, formatos de archivo o plataformas, actualiza el
  [README](../README.md) en el mismo PR.

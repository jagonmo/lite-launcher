# LiteLauncher

Launcher ligero a pantalla completa para jugar con control. Pensado como home app del
modo Xbox (Full Screen Experience) en portátiles con Windows como la ROG Ally, y también
funciona en Linux de escritorio.

Escrito en Rust con SDL2.

- Lee las bibliotecas directo de disco y registro, sin abrir ningún launcher.
- Solo redibuja cuando algo cambia: en reposo no consume CPU.
- Mientras un juego tiene el foco no dibuja nada e ignora el control.
- Al volver de un juego vuelve a escanear la biblioteca.
- Idioma: el del sistema si hay traducción (por ahora español); si no, inglés.

## Descargar

GitHub Actions compila en cada push para **Windows** y **Linux**:

- **Cada push a `main`** (o "Run workflow"): pestaña **Actions** → la ejecución → *Artifacts*.
- **Cada tag `v*`**: además crea un **Release** con `LiteLauncher.exe` y `LiteLauncher-linux-x64.tar.gz`:

```bash
git tag v0.1.0
git push origin v0.1.0
```

En Windows es un solo `.exe` sin DLLs (SDL2 va compilado dentro).
En Linux usa el SDL2 del sistema (`libsdl2-2.0-0` en Debian/Ubuntu; SteamOS ya lo trae).

## Controles

| Control             | Teclado | Acción              |
|---------------------|---------|---------------------|
| D-pad / stick izq.  | Flechas | Moverse             |
| A                   | Enter   | Jugar               |
| Y                   | F5      | Volver a escanear   |
| —                   | Esc     | Salir (desarrollo)  |

## Plataformas

| Plataforma | Windows | Linux | Cómo lanza |
|------------|---------|-------|------------|
| Steam      | registro `HKCU\Software\Valve\Steam` → `libraryfolders.vdf` → `appmanifest_*.acf` | `~/.local/share/Steam`, `~/.steam/steam`, Flatpak | `steam://rungameid/<appid>` |
| Epic       | `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests\*.item` | pendiente (vía Heroic) | `com.epicgames.launcher://…?action=launch&silent=true` |

Se ignoran redistributables, Proton y los runtimes de Steam para Linux, DLC de Epic e
instalaciones incompletas.

## Compilar localmente

```bash
# Linux
sudo apt install libsdl2-dev     # o el equivalente de tu distro
cargo run --release

# Windows (Visual Studio Build Tools + CMake): SDL2 se compila solo
cargo run --release
```

Opciones útiles al desarrollar:

| Opción | Qué hace |
|--------|----------|
| `--windowed` | Ventana de 1280×720 en vez de pantalla completa |
| `--list` | Imprime los juegos detectados y sale |
| `--demo` | Usa una biblioteca de ejemplo |
| `--screenshot archivo.bmp` | Dibuja un cuadro, lo guarda y sale (con `--select N`, `--status`) |

Variables de entorno: `LITELAUNCHER_LANG` (p. ej. `en-US`, `es-MX`) fuerza el idioma;
`LITELAUNCHER_FONT` / `LITELAUNCHER_FONT_BOLD` eligen la fuente.

## Usarlo como home app del modo Xbox

1. Instala [AnyFSE](https://codeberg.org/ashpynov/AnyFSE).
2. Abre AnyFSE desde el menú Inicio → clic derecho → **Configure** → *custom executable* → `LiteLauncher.exe`.
3. En **Configuración → Juegos → Experiencia de pantalla completa**, elige AnyFSE como home app.

## Estructura

```
src/
  main.rs          ventana, dibujo, control y bucle de eventos
  text.rs          texto con fontdue (Rust puro)
  i18n.rs          textos e idioma del sistema
  platform.rs      lo que depende del SO (rutas de Steam, abrir URIs, fuentes)
  library/
    mod.rs         Game y scan_all()
    vdf.rs         lector del formato VDF/ACF de Valve
    steam.rs       Steam
    epic.rs        Epic Games
```

## Próximos pasos

Diseño ya definido (maquetas): estilo de inicio con tarjeta destacada y filas, portadas reales
de Steam, favoritos organizables, barra con Wi-Fi/Bluetooth/batería, color de acento
(fijo o sincronizado con el fondo), fondos estáticos/animados, animación de inicio con la
pluma y su sonido, e idiomas en archivos `lang/*.json`.

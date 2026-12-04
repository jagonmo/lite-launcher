# LiteLauncher

Launcher ligero a pantalla completa para jugar con control. Pensado como home app del
modo Xbox (Full Screen Experience) en portátiles con Windows como la ROG Ally, y también
funciona en Linux de escritorio.

Escrito en Rust con SDL2.

- Lee las bibliotecas directo de disco y registro, sin abrir ningún launcher.
- Inicio con **tarjeta destacada** ("Continuar jugando"), **recientes** y **filas por plataforma**,
  con las portadas, el arte de fondo y los logos que Steam ya tiene en tu disco.
- **Barra superior** con hora, Bluetooth, Wi-Fi y batería.
- **Animación de inicio** con la pluma y su sonido (se pueden desactivar).
- **Botones en pantalla según tu control**: Xbox (A/Y), PlayStation (✕/△), Nintendo (B/X),
  otro control, o teclado y ratón (Enter/F5, clic y rueda). Cambia solo al usar otro dispositivo.
- Solo redibuja mientras hay algo animándose: en reposo no consume CPU.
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

| Control             | Teclado / ratón        | Acción              |
|---------------------|------------------------|---------------------|
| D-pad / stick izq.  | Flechas / rueda        | Moverse             |
| A (✕ en PlayStation, B en Nintendo) | Enter / clic | Jugar · cambiar una opción |
| B (○ en PlayStation, A en Nintendo) | Esc / Retroceso | Volver |
| Y (△, X en Nintendo) | F5                    | Volver a escanear   |
| X (□ en PlayStation, Y en Nintendo) | tecla X / clic derecho | Cerrar la tienda seleccionada |
| Menú / Start (＋ en Nintendo) | Esc en Inicio · engrane ⚙ | Abrir o cerrar Ajustes |
| —                   | pasar el ratón         | Ilumina la tarjeta u opción como si la eligieras con flechas |
| —                   | clic / toque en la barra inferior | Los botones de abajo (Jugar, Ajustes…) se pueden pulsar |

## Fondos de pantalla

Incluye cuatro fondos originales: Aurora (animado), Nebulosa, Dunas y Ondas. Además puedes
copiar imágenes a la carpeta `wallpapers` (junto a `settings.json`; Ajustes → Fondo de pantalla →
"Abrir carpeta de fondos" la abre) y elígelas en Ajustes con izquierda/derecha.

- Fijos: PNG, JPG, BMP y WebP. Se reducen al tamaño de la pantalla para no gastar memoria.
- Animados: GIF y WebP animado. Se decodifican cuadro a cuadro, solo se redibuja al ritmo de la
  animación y se pausan mientras juegas (cuando LiteLauncher no está en primer plano).
- Video (MP4) no: necesitaría incluir un decodificador de video pesado. Puedes convertirlo a
  WebP animado, por ejemplo: `ffmpeg -i fondo.mp4 -vf "fps=24,scale=1280:-1" -loop 0 fondo.webp`.
- "Color de acento según el fondo" toma el tono principal de la imagen; elegir un color a mano lo
  desactiva.

## Steam sin ventana

En Windows los juegos de Steam se abren con `steam.exe -silent -applaunch <id>`: si Steam no
estaba abierto, arranca solo en la bandeja del sistema, sin ventana ni Big Picture. Steam
tiene que seguir corriendo mientras juegas (la mayoría de los juegos lo exigen).

## Tiendas

Junto al título hay íconos pequeños de las tiendas instaladas (Steam, Epic Games y la app de
Xbox en Windows; Steam en Linux). Sube desde "Continuar jugando" para llegar a ellos:

- **A / Enter / clic:** abre la tienda (Steam en modo Big Picture, cómodo con control).
- **X / tecla X / clic derecho:** la cierra. Un punto debajo del ícono indica que está abierta.
- Al volver a LiteLauncher la biblioteca se actualiza sola, así que lo que descargaste aparece.

Los íconos se toman de las tiendas instaladas en tu equipo. En el Modo Juego de SteamOS no
aparecen (ver [Usarlo en SteamOS](#usarlo-en-steamos-steam-deck-modo-juego)).

## Ajustes

Desde el engrane ⚙ junto al reloj, el botón Menú/Start o Esc:

- **Apariencia:** color de acento (8 colores o tono personalizado con barra), animación de
  inicio, sonido del latido y reloj de 24 h / 12 h.
- **Accesos a tiendas:** mostrar u ocultar los íconos de tiendas de la barra superior.
- **Fondo de pantalla:** elige una imagen de la carpeta `wallpapers` (o la portada del juego,
  por defecto) y si el color de acento se toma del fondo.
- **Idioma:** automático (idioma del sistema), español o inglés.
- **Acerca de:** versión y carpeta de configuración.

Los cambios se aplican al momento y se guardan en `settings.json` (junto a `games.json`), que
también puedes editar a mano:

```json
{
  "accent": "#5AAAFF",
  "boot_animation": true,
  "boot_sound": true,
  "clock_24h": true,
  "language": "auto",
  "show_stores": true,
  "wallpaper": "aurora.gif",
  "accent_sync": true
}
```

`state.json` (en la misma carpeta) guarda cuándo lanzaste cada juego desde LiteLauncher, para
"Continuar jugando" también con Epic y juegos agregados a mano.

## Plataformas

| Plataforma | Windows | Linux | Cómo lanza |
|------------|---------|-------|------------|
| Steam      | registro `HKCU\Software\Valve\Steam` → `libraryfolders.vdf` → `appmanifest_*.acf` | `~/.local/share/Steam`, `~/.steam/steam`, Flatpak | `steam://rungameid/<appid>` |
| Epic       | `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests\*.item` | pendiente (vía Heroic) | `com.epicgames.launcher://…?action=launch&silent=true` |
| Manual     | `games.json` | `games.json` | el ejecutable o comando indicado |

Se ignoran redistributables, Proton y los runtimes de Steam para Linux, DLC de Epic e
instalaciones incompletas.

## Agregar juegos o apps a mano (Moonlight, Cartridges, .exe sueltos…)

Hay tres formas, y las tres escriben en el mismo archivo `games.json`:

1. **Arrastrar y soltar** un `.exe`, acceso directo (`.lnk`) o AppImage sobre la ventana de LiteLauncher.
2. **Línea de comandos:** `LiteLauncher.exe --add "D:\Juegos\MiJuego\juego.exe" --name "Mi juego"`
3. **Editar `games.json`** a mano (para argumentos, carpeta de trabajo o comandos como `flatpak`).

Dónde está `games.json` (`--config` muestra la ruta exacta):

| Sistema | Ruta |
|---------|------|
| Windows | `%APPDATA%\LiteLauncher\games.json` |
| Linux   | `~/.config/litelauncher/games.json` |
| Portátil | si existe un `games.json` junto al ejecutable, se usa ese |

Formato (ver también `games.example.json`):

```json
{
  "games": [
    { "name": "Moonlight", "path": "C:\\Program Files\\Moonlight Game Streaming\\Moonlight.exe", "platform": "App" },
    { "name": "Mi juego", "path": "D:\\Juegos\\MiJuego\\juego.exe", "args": ["-windowed", "-nointro"] },
    { "name": "Emulador", "path": "D:\\Emus\\emu.lnk" },
    { "name": "Cartridges", "path": "flatpak", "args": ["run", "page.kramo.Cartridges"], "platform": "App" },
    { "name": "Moonlight (Linux)", "path": "flatpak", "args": ["run", "com.moonlight_stream.Moonlight"], "platform": "App" }
  ]
}
```

| Campo | Obligatorio | Qué es |
|-------|-------------|--------|
| `path` | sí | Ejecutable, acceso directo, comando del PATH o URI (`algo://…`) |
| `name` | no | Nombre a mostrar (por defecto, el del archivo) |
| `args` | no | Lista de argumentos (`["-a", "con espacios"]`) |
| `workdir` | no | Carpeta de trabajo (por defecto, la del ejecutable) |
| `platform` | no | Etiqueta en la tarjeta (por defecto `PC`) |
| `cover` / `hero` / `logo` | no | Imágenes propias (JPG/PNG): portada vertical, arte ancho y logo |

En Windows, los accesos directos (`.lnk`, `.url`), los `.bat` y los programas que piden
administrador se abren a través del shell, así que aparece el aviso normal de UAC.
Los cambios al archivo se ven al volver al launcher, o presionando **Y**.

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
| `--list` | Imprime los juegos detectados y sale (en Windows: `LiteLauncher.exe --list > juegos.txt`) |
| `--add <ruta> [--name <nombre>]` | Agrega un juego/app a `games.json` |
| `--launch "<nombre>"` | Abre un juego por nombre y sale (útil para accesos directos) |
| `--config` | Muestra dónde está `games.json` |
| `--demo` | Usa una biblioteca de ejemplo |
| `--size 1920x1080` | Ventana de ese tamaño |
| `--screenshot archivo.bmp` | Dibuja un cuadro, lo guarda y sale (`--at <seg>`, `--focus row:0:3`, `--input ps`, `--status`) |

Variables de entorno: `LITELAUNCHER_TRACE=1` imprime por qué se redibuja cada cuadro;
`LITELAUNCHER_LANG` (p. ej. `en-US`, `es-MX`) fuerza el idioma;
`LITELAUNCHER_FONT` / `LITELAUNCHER_FONT_BOLD` eligen la fuente; `LITELAUNCHER_CONFIG`
usa otro `games.json`; `LITELAUNCHER_GAMEMODE=1` (o `0`) fuerza el comportamiento del Modo Juego
de SteamOS.

## Usarlo como home app del modo Xbox

1. Instala [AnyFSE](https://codeberg.org/ashpynov/AnyFSE).
2. Abre AnyFSE desde el menú Inicio → clic derecho → **Configure** → *custom executable* → `LiteLauncher.exe`.
3. En **Configuración → Juegos → Experiencia de pantalla completa**, elige AnyFSE como home app.

## Usarlo en SteamOS (Steam Deck, Modo Juego)

En el Modo Juego la pantalla la controla Steam: solo se ve lo que Steam abre. Por eso
LiteLauncher se agrega a Steam como juego que no es de Steam y se abre desde la biblioteca.

1. Cambia al **Modo Escritorio**.
2. Descarga `LiteLauncher-linux-x64.tar.gz` del último
   [Release](https://github.com/jagonmo/lite-launcher/releases) y extráelo en una carpeta fija,
   por ejemplo `~/Applications/LiteLauncher/`. Comprueba que se puede ejecutar
   (`chmod +x ~/Applications/LiteLauncher/litelauncher`).
3. Abre Steam → **Juegos → Añadir un juego que no es de Steam a mi biblioteca** → **Explorar** →
   elige `litelauncher` → **Añadir los programas seleccionados**.
4. Opcional: en las propiedades del acceso cámbiale el nombre a "LiteLauncher" y ponle arte
   (los íconos están en la carpeta `assets` del repositorio).
5. Vuelve al **Modo Juego** y ábrelo desde la biblioteca (colección *Juegos que no son de Steam*).

No hace falta ninguna opción de lanzamiento: ya abre a pantalla completa. Si un juego no aparece,
en el Modo Escritorio `litelauncher --list` muestra lo que detecta.

Diferencias en el Modo Juego (se detecta por la sesión de gamescope):

- **Sin íconos de tiendas.** Steam ya es la pantalla de inicio y cerrarlo terminaría la sesión.
- Steam cuenta todo lo que abras desde LiteLauncher como tiempo jugado en "LiteLauncher".
- Para salir de LiteLauncher usa el botón Steam → **Salir del juego**.

Por probar en un Steam Deck (avísanos cómo te va abriendo un issue):

- Abrir juegos de Steam desde LiteLauncher y volver a él al cerrarlos.
- Que la biblioteca se actualice al volver de un juego.
- Juegos y apps de `games.json` (por ejemplo `flatpak run …` o Heroic).

## Estructura

Más detalle en [docs/ARQUITECTURA.md](docs/ARQUITECTURA.md) (cómo funciona) y
[docs/DESARROLLO.md](docs/DESARROLLO.md) (pruebas, capturas, CI y versiones).

```
src/
  main.rs          ventana, eventos, control/teclado/ratón y opciones de línea de comandos
  ui.rs            inicio estilo C, barra de estado, navegación y animación de arranque
  ui/
    settings_view.rs  pantalla de Ajustes
  stores.rs        accesos a tiendas (abrir, cerrar, saber si están abiertas, íconos)
  wallpaper.rs     fondos de pantalla fijos y animados, acento según el fondo
  art.rs           carga de portadas/arte en hilos aparte
  gfx.rs           esquinas redondeadas, sombras, recortes (en CPU, una vez)
  input.rs         detectar Xbox / PlayStation / Nintendo / teclado
  status.rs        hora, batería, Wi-Fi, Bluetooth
  settings.rs      settings.json
  state.rs         state.json (última vez jugado)
  sound.rs         sonido del latido
  text.rs          texto con fontdue (Rust puro)
  i18n.rs          textos e idioma del sistema
  platform.rs      lo que depende del SO (rutas de Steam, abrir URIs, fuentes)
  library/
    mod.rs         Game y scan_all()
    vdf.rs         lector del formato VDF/ACF de Valve
    steam.rs       Steam
    epic.rs        Epic Games
    custom.rs      juegos/apps agregados a mano (games.json)
```

## Próximos pasos

Favoritos organizables (menú X y modo organizar), Epic en Linux vía Heroic e idiomas en
archivos `lang/*.json`.

# Arquitectura

Cómo está armado LiteLauncher por dentro. Para usarlo, ver el [README](../README.md); para
compilar, probar y publicar, ver [DESARROLLO.md](DESARROLLO.md).

## Objetivos que guían el diseño

1. **Ligero.** Un solo binario, pocas dependencias, sin framework de interfaz ni runtime async.
   En Windows SDL2 va compilado dentro del `.exe`.
2. **Cero consumo en reposo.** Solo se redibuja si algo cambió o se está animando.
3. **No estorbar al juego.** Con un juego en primer plano no se dibuja nada, se ignora el
   control y los fondos animados se pausan.
4. **No abrir launchers.** Las bibliotecas se leen directo de disco y registro.
5. **No romper archivos del usuario.** `games.json` y `settings.json` se editan a mano también.

## Flujo general

```
main()
 ├─ opciones sin ventana: --add, --config, --launch, --list  → salen antes de iniciar SDL
 ├─ SDL: ventana (pantalla completa o --windowed/--size), canvas acelerado (o software)
 ├─ hilos de fondo: art::Loader (2 hilos), status::spawn_monitor, tiendas, fondo animado
 ├─ App::new(...)  → set_stores, load_wallpaper, rescan (o --demo)
 ├─ --screenshot: navega hasta el foco pedido, espera el arte, guarda un BMP y sale
 └─ run(): bucle de eventos
```

### El bucle (`main.rs::run`)

Cada vuelta:

1. `app.poll_background()` recoge lo que llegó de los hilos (arte, red, tiendas, cuadros del
   fondo animado).
2. Si la ventana tiene el foco y `app.dirty || app.animating`, dibuja un cuadro.
3. Espera el siguiente evento con `wait_event_timeout`. El tiempo de espera es el mínimo entre:
   el próximo cambio de minuto (reloj), 16 ms si hay animación, la repetición de una dirección
   sostenida, el fin de un mensaje de estado y `App::next_wake()` (siguiente cuadro del fondo
   animado).
4. Procesa ese evento y todos los pendientes con `handle()`.
5. Repetición de teclas/D-pad (350 ms de retardo, luego cada 110 ms), expiración del mensaje de
   estado y tic del reloj.

Los hilos despiertan el bucle empujando un evento SDL propio (`Wake`) mediante el `waker` de
`main.rs`; así el hilo principal puede dormir sin sondear.

`LITELAUNCHER_TRACE=1` imprime por qué se dibuja cada cuadro (`dirty`, `animating`,
`anim_reason`). En reposo no debe aparecer nada.

### Entrada

`handle()` traduce eventos SDL a llamadas de `App`:

| Evento | Llamada |
|--------|---------|
| D-pad, flechas, stick izquierdo (umbral 16000), rueda | `App::step(Dir)` |
| A / Enter / clic izquierdo | `confirm()` / `click()` |
| B / Esc / Retroceso | `back()` (Esc en Inicio abre Ajustes) |
| Y / F5 | `rescan()` |
| X / tecla X / clic derecho | `secondary()` / `right_click()` (cerrar tienda) |
| Start / Back | `toggle_settings()` |
| Movimiento del ratón | `hover()` |
| Soltar archivo en la ventana | `library::custom::add` → `games.json` |
| `FocusGained` | `rescan()` + refrescar tiendas |
| `FocusLost` | `focused = false`, suelta direcciones sostenidas |

Cada evento llama a `used()` con el dispositivo que lo produjo (`input::InputKind`); eso cambia
los glifos de los botones en pantalla y muestra u oculta el cursor. El tipo de control se
detecta con `SDL_GameControllerTypeForIndex` y, si SDL no lo sabe, por el nombre.

## `App` (`ui.rs`)

Un solo `struct App` concentra el estado y el dibujo. Sus partes:

- **Biblioteca:** `games`, y derivados `recents` (tarjeta destacada + laterales) y `rows`
  (una fila por plataforma).
- **Navegación:** `screen` (`Home` / `Settings`), `focus: Option<Focus>` con
  `Feature | Side(k) | Row(r, c) | Store(i)`, desplazamientos animados `row_scroll` /
  `page_scroll` que se acercan a sus objetivos con `approach()`.
- **Disposición:** `Lay` calcula todas las medidas a partir de un diseño de 1920×1080
  escalado por `sc`. Todo tamaño se multiplica por `sc`.
- **Ratón:** cada cuadro registra zonas clicables en `hits`; `hit_at` las consulta.
  `mouse_away` oculta el resaltado cuando el puntero sale de todo.
- **Cachés de texturas:** `arts`, `texts`, `shapes` (claves de texto que incluyen el tamaño),
  más `icons`, `store_tex` y el fondo `wall`. El orden de los campos importa: Rust los destruye
  en orden de declaración y todas las texturas deben destruirse antes que `canvas`
  (feature `unsafe_textures` de `sdl2`).
- **Estado:** `dirty`, `animating`, `anim_reason`, `focused`, `status` / `status_until`.

`render()` dibuja según el tiempo desde el arranque: animación de inicio (pluma, latido y su
sonido; `T_LAND`, `T_UI`, `T_DONE`, ralentizada por `BOOT_SLOW`), luego `draw_home` o la
pantalla de Ajustes, `draw_topbar` (título, tiendas, hora, Bluetooth, Wi-Fi, batería, engrane)
y `draw_footer` (glifos de botones según el control).

### Ajustes (`ui/settings_view.rs`)

Secciones fijas (Apariencia, Fondo de pantalla, Idioma, Acerca de). Cada sección es una lista
de `Item`; `adjust(item, ±1)` responde a izquierda/derecha y `activate(item)` a A/Enter/clic.
Todo cambio pasa por `apply_settings()`, que guarda `settings.json` al momento, cambia el
idioma (vaciando la caché de textos) y redibuja.

## Bibliotecas (`library/`)

Todas las fuentes producen `Game`:

```rust
pub struct Game {
    pub id: String,        // "steam:620", "epic:Dove", "pc:<ruta>"
    pub name: String,
    pub platform: String,  // etiqueta: "Steam", "Epic", "PC", "App"…
    pub launch: Launch,    // Uri(..) o Exec { program, args, workdir }
    pub art: Art,          // cover / hero / logo opcionales en disco
    pub last_played: i64,  // segundos Unix, 0 = nunca
}
```

`scan_all()` junta Steam + Epic + `games.json`, mezcla las fechas con `state.json` (lo que
LiteLauncher lanzó) y ordena por nombre.

| Fuente | Dónde lee | Filtra |
|--------|-----------|--------|
| `steam.rs` | `libraryfolders.vdf` → `steamapps/appmanifest_*.acf` con `vdf.rs`; arte en `appcache/librarycache` (esquema plano y por carpeta) | `StateFlags` sin bit 4, redistributables, Proton, Steam Linux Runtime |
| `epic.rs` | `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests\*.item` (solo Windows) | DLC (`MainGameAppName` distinto), `bIsIncompleteInstall` |
| `custom.rs` | `games.json` (objeto `{"games": [...]}` o lista directa) | entradas sin `path` |

`launch()` abre el juego y, si funcionó, lo registra en `state.json`. En Windows los juegos de
Steam con appid numérico usan `steam.exe -silent -applaunch <id>` para que Steam no muestre su
ventana; todo lo demás pasa por `platform::open_uri` o `platform::run_program`.

## Tiendas (`stores.rs`)

Íconos en la barra superior para abrir o cerrar Steam (Big Picture), Epic Games y la app de
Xbox (Windows); en Linux solo Steam. Cada `Store` dice cómo abrirse (`Open::Uri` o
`Open::Package` con AUMID), cómo cerrarse (`Close::Uri("steam://exit")` o `Close::Kill` de sus
procesos) y qué procesos indican que está abierta. Saber si están abiertas requiere listar
procesos (`tasklist` / `/proc`), así que se hace en un hilo (`App::refresh_stores`) con
reintentos diferidos. En Windows el ícono se extrae del ejecutable instalado.

En el Modo Juego de SteamOS (`platform::game_mode()`) Linux no muestra tiendas: Steam es la
interfaz de la sesión, Big Picture no aplica y `steam://exit` cerraría la sesión entera.

## Arte (`art.rs`, `gfx.rs`)

`App::art()` pide una imagen con una clave `"{Kind:?}:{id}:{w}x{h}"`. Si no está en caché ni
pendiente, manda un `Request` al `Loader`, que en un hilo aparte decodifica la primera ruta
legible, la recorta al tamaño exacto (`fill_crop`), redondea esquinas, oscurece o difumina según
el `Kind` (`Cover`, `Feature`, `Side`, `Logo`, `Background`) y devuelve RGBA. Si no hay arte,
genera un respaldo con color derivado del nombre (`fallback_art`) y se dibuja el título encima.
El hilo principal solo sube la textura al GPU.

`gfx.rs` son operaciones en CPU que se hacen una sola vez por tamaño: rectángulos y anillos
redondeados por SDF, sombras, recortes, sombreados, desenfoque, HSV y `parse_hex`.

## Fondos de pantalla (`wallpaper.rs`)

Archivos en `<carpeta de configuración>/wallpapers`. Fijos (PNG, JPG, BMP, WebP) se reducen al
tamaño de la pantalla. Animados (GIF, WebP) se decodifican cuadro a cuadro en un hilo con un
canal de capacidad 1: el hilo nunca adelanta más de un cuadro y solo se redibuja al ritmo de la
animación (`next_wake`). Con `accent_sync` el color de acento sale del tono dominante de la
imagen (`accent_from`).

## Barra de estado (`status.rs`)

Hora (`chrono`, 24 h / 12 h), batería (SDL), Wi-Fi (`netsh wlan show interfaces` en Windows,
`/proc/net/wireless` en Linux) y Bluetooth (`BluetoothFindFirstRadio` en Windows, `/sys/class/rfkill` en Linux).
Wi-Fi y Bluetooth se consultan cada 10 s en un hilo (`spawn_monitor`) que solo avisa cuando
cambian.

## Texto (`text.rs`) e idiomas (`i18n.rs`)

`fontdue` rasteriza con fuentes del sistema (Segoe UI / Arial en Windows; Noto Sans / DejaVu
Sans en Linux), sobrescribibles con `LITELAUNCHER_FONT` y `LITELAUNCHER_FONT_BOLD`.
Los textos son un `struct Strings` con una constante por idioma (`EN`, `ES`). El idioma es el
de `settings.json` o, en automático, el del sistema (`LITELAUNCHER_LANG` lo fuerza); cualquier
locale sin traducción cae a inglés.

## Archivos del usuario

Todos viven en la misma carpeta (`platform::config_dir_in_use`):

| Archivo | Quién lo escribe | Notas |
|---------|------------------|-------|
| `games.json` | usuario, `--add`, arrastrar y soltar | si no se puede leer, `add` se niega a sobrescribirlo |
| `settings.json` | pantalla de Ajustes | al guardar se conservan claves desconocidas |
| `state.json` | `library::launch` | id → última vez lanzado |
| `wallpapers/` | usuario | se crea al consultarla |

Ubicación: junto al ejecutable si ahí existe `games.json` (modo portátil); si no,
`%APPDATA%\LiteLauncher` en Windows o `$XDG_CONFIG_HOME/litelauncher` (normalmente
`~/.config/litelauncher`) en Linux. `LITELAUNCHER_CONFIG` apunta a otro `games.json`.

## Código por sistema operativo

Lo dependiente del SO está en `platform.rs` y en funciones con `#[cfg(windows)]` /
`#[cfg(not(windows))]` en `stores.rs`, `status.rs` y `library/`. Cada función de un lado tiene
su gemela del otro con la misma firma. Las que solo usa un sistema llevan
`#[cfg_attr(not(windows), allow(dead_code))]` para que la compilación de Linux no avise.

## SteamOS y el Modo Juego

En el Modo Juego la pantalla la maneja gamescope y solo muestra lo que Steam abre, así que
LiteLauncher se instala como juego que no es de Steam (sin plugin de Decky: un proceso abierto
desde un plugin no se vería). `platform::game_mode()` reconoce cualquier sesión de gamescope
(SteamOS, Bazzite, ChimeraOS) por `XDG_CURRENT_DESKTOP=gamescope` o `GAMESCOPE_WAYLAND_DISPLAY`;
`LITELAUNCHER_GAMEMODE=1` / `0` lo fuerza. La lógica está en `game_mode_from`, que recibe el
lector de variables para poder probarla.

Ahí Steam es la sesión: nada debe cerrarlo ni reiniciarlo. Lo que dependa del Modo Juego
consulta `game_mode()` (hoy solo `stores::detect`). Falta probar en un Deck cómo se comportan
los juegos de Steam abiertos desde el acceso de LiteLauncher y los eventos de foco de SDL bajo
gamescope.

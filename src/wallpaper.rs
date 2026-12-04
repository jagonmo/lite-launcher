//! Fondos de pantalla: cuatro incluidos en el programa y los que copies a la carpeta
//! `wallpapers` junto a la configuración (PNG, JPG, BMP, WebP; animados en GIF y WebP).
//!
//! Las animaciones se decodifican cuadro a cuadro en un hilo con un canal de capacidad 1: si la
//! interfaz deja de pedir cuadros (por ejemplo, mientras juegas) el hilo se queda esperando y no
//! gasta CPU ni memoria extra.

use image::codecs::gif::GifDecoder;
use image::codecs::webp::WebPDecoder;
use image::{imageops, AnimationDecoder, Frame, RgbaImage};
use std::fs::File;
use std::io::{BufRead, BufReader, Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{sync_channel, Receiver};
use std::time::Duration;

const EXTS: [&str; 6] = ["png", "jpg", "jpeg", "bmp", "gif", "webp"];
/// Duración mínima de un cuadro (algunos GIF declaran 0 ms).
const MIN_DELAY: Duration = Duration::from_millis(20);

pub type Rgb = (u8, u8, u8);

/// Prefijo en `settings.json` de los fondos incluidos.
const BUILTIN: &str = "builtin:";

/// Fondos incluidos: id, archivo y nombre (español, inglés).
const BUILTINS: [(&str, &[u8], &str, &str); 4] = [
    (
        "aurora.webp",
        include_bytes!("../assets/wallpapers/aurora.webp"),
        "Aurora",
        "Aurora",
    ),
    (
        "nebulosa.jpg",
        include_bytes!("../assets/wallpapers/nebulosa.jpg"),
        "Nebulosa",
        "Nebula",
    ),
    (
        "dunas.jpg",
        include_bytes!("../assets/wallpapers/dunas.jpg"),
        "Dunas",
        "Dunes",
    ),
    (
        "ondas.jpg",
        include_bytes!("../assets/wallpapers/ondas.jpg"),
        "Ondas",
        "Waves",
    ),
];

fn builtin(name: &str) -> Option<&'static [u8]> {
    let id = name.strip_prefix(BUILTIN)?;
    BUILTINS.iter().find(|b| b.0 == id).map(|b| b.1)
}

/// Nombre a mostrar: los incluidos por su nombre, los propios por su archivo.
pub fn display_name(name: &str, es: bool) -> String {
    let id = name.strip_prefix(BUILTIN).unwrap_or("");
    match BUILTINS.iter().find(|b| b.0 == id) {
        Some(b) => (if es { b.2 } else { b.3 }).to_string(),
        None => name.to_string(),
    }
}

/// Cantidad de fondos propios en la carpeta (sin contar los incluidos).
pub fn own_count(list: &[String]) -> usize {
    list.iter().filter(|n| !n.starts_with(BUILTIN)).count()
}

/// De dónde se lee un fondo.
#[derive(Clone)]
enum Src {
    File(PathBuf),
    Mem(&'static [u8]),
}

trait Input: BufRead + Seek {}
impl<T: BufRead + Seek> Input for T {}

impl Src {
    fn of(name: &str) -> Src {
        match builtin(name) {
            Some(b) => Src::Mem(b),
            None => Src::File(dir().join(name)),
        }
    }
    fn ext(&self, name: &str) -> String {
        ext(Path::new(name))
    }
    fn reader(&self) -> Option<Box<dyn Input + Send>> {
        Some(match self {
            Src::File(p) => Box::new(BufReader::new(File::open(p).ok()?)),
            Src::Mem(b) => Box::new(Cursor::new(*b)),
        })
    }
}

/// Carpeta de fondos (se crea si no existe).
pub fn dir() -> PathBuf {
    let d = crate::platform::config_dir_in_use().join("wallpapers");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Fondos disponibles: los incluidos y luego los de la carpeta, en orden alfabético.
pub fn list() -> Vec<String> {
    let mut all: Vec<String> = BUILTINS
        .iter()
        .map(|b| format!("{BUILTIN}{}", b.0))
        .collect();
    let Ok(rd) = std::fs::read_dir(dir()) else {
        return all;
    };
    let mut v: Vec<String> = rd
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| has_image_ext(n))
        .collect();
    v.sort_by_key(|n| n.to_lowercase());
    all.extend(v);
    all
}

fn has_image_ext(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

fn ext(p: &Path) -> String {
    p.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub enum Wall {
    Static(RgbaImage),
    /// Primer cuadro y el canal por el que llegan los siguientes, con su duración.
    Anim {
        first: RgbaImage,
        first_delay: Duration,
        frames: Receiver<(RgbaImage, Duration)>,
    },
}

impl Wall {
    pub fn image(&self) -> &RgbaImage {
        match self {
            Wall::Static(i) => i,
            Wall::Anim { first, .. } => first,
        }
    }
}

/// Carga un fondo por su nombre (incluido o de la carpeta). Las imágenes más grandes que
/// `max` se reducen para no ocupar memoria de más.
pub fn load(name: &str, max: (u32, u32)) -> Option<Wall> {
    let src = Src::of(name);
    match src.ext(name).as_str() {
        "gif" | "webp" => load_anim(src, name, max),
        _ => {
            let mut r = src.reader()?;
            let mut buf = Vec::new();
            r.read_to_end(&mut buf).ok()?;
            Some(Wall::Static(fit(
                image::load_from_memory(&buf).ok()?.to_rgba8(),
                max,
            )))
        }
    }
}

type Frames = Box<dyn Iterator<Item = image::ImageResult<Frame>>>;

fn frames_of(src: &Src, ext: &str) -> Option<Frames> {
    let r = src.reader()?;
    Some(match ext {
        "gif" => Box::new(GifDecoder::new(r).ok()?.into_frames()),
        _ => Box::new(WebPDecoder::new(r).ok()?.into_frames()),
    })
}

fn delay(f: &Frame) -> Duration {
    let (n, d) = f.delay().numer_denom_ms();
    Duration::from_millis(u64::from(n) / u64::from(d.max(1))).max(MIN_DELAY)
}

fn load_anim(src: Src, name: &str, max: (u32, u32)) -> Option<Wall> {
    let ext = src.ext(name);
    // Un WebP fijo también pasa por aquí: si tiene un solo cuadro, es un fondo fijo.
    let mut it = frames_of(&src, &ext)?;
    let f0 = it.next()?.ok()?;
    let first_delay = delay(&f0);
    let first = fit(f0.into_buffer(), max);
    if !matches!(it.next(), Some(Ok(_))) {
        return Some(Wall::Static(first));
    }
    drop(it);
    let (tx, rx) = sync_channel(1);
    std::thread::spawn(move || {
        // La primera vuelta empieza en el segundo cuadro (el primero ya se mostró).
        let mut skip = 1;
        loop {
            let Some(frames) = frames_of(&src, &ext) else {
                return;
            };
            let mut sent = 0;
            for f in frames.skip(skip) {
                let Ok(f) = f else { break };
                let d = delay(&f);
                if tx.send((fit(f.into_buffer(), max), d)).is_err() {
                    return; // el fondo cambió o se cerró la app
                }
                sent += 1;
            }
            if sent == 0 && skip == 0 {
                return; // archivo ilegible: no dar vueltas en vacío
            }
            skip = 0;
        }
    });
    Some(Wall::Anim {
        first,
        first_delay,
        frames: rx,
    })
}
/// Reduce la imagen si es más grande que `max` (conservando proporción).
fn fit(img: RgbaImage, max: (u32, u32)) -> RgbaImage {
    let (w, h) = img.dimensions();
    let k = (max.0 as f32 / w as f32).max(max.1 as f32 / h as f32);
    if k >= 1.0 || max.0 == 0 {
        return img;
    }
    let (nw, nh) = (
        ((w as f32 * k).round() as u32).max(1),
        ((h as f32 * k).round() as u32).max(1),
    );
    imageops::resize(&img, nw, nh, imageops::FilterType::Triangle)
}

/// Color de acento sacado del fondo: el tono más presente entre los píxeles con color,
/// con la misma saturación y brillo que los colores de Ajustes. `None` si es casi gris.
pub fn accent_from(img: &RgbaImage) -> Option<Rgb> {
    let small = imageops::thumbnail(img, 48, 48);
    let mut bins = [(0.0f32, 0.0f32, 0.0f32); 36]; // peso, suma sen, suma cos
    for p in small.pixels() {
        let (h, s, v) = crate::gfx::to_hsv((p[0], p[1], p[2]));
        if s < 0.25 || v < 0.25 || p[3] < 128 {
            continue;
        }
        let w = s * v;
        let b = &mut bins[((h / 10.0) as usize).min(35)];
        let r = h.to_radians();
        b.0 += w;
        b.1 += w * r.sin();
        b.2 += w * r.cos();
    }
    let total: f32 = bins.iter().map(|b| b.0).sum();
    // Juntar cada casilla con sus vecinas para no partir un tono entre dos.
    let best = (0..36)
        .max_by(|&a, &b| {
            let s = |i: usize| bins[(i + 35) % 36].0 + bins[i].0 + bins[(i + 1) % 36].0;
            s(a).total_cmp(&s(b))
        })
        .filter(|_| total > 0.0)?;
    let (mut ws, mut wc, mut wt) = (0.0, 0.0, 0.0);
    for i in [(best + 35) % 36, best, (best + 1) % 36] {
        wt += bins[i].0;
        ws += bins[i].1;
        wc += bins[i].2;
    }
    // Muy poco color en la imagen: mejor no cambiar el acento.
    if wt < 0.03 * (small.width() * small.height()) as f32 {
        return None;
    }
    let h = ws.atan2(wc).to_degrees().rem_euclid(360.0);
    Some(crate::gfx::hsv(h, 0.62, 0.98))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incluidos_se_cargan() {
        let l = list();
        assert!(l.len() >= BUILTINS.len());
        for b in BUILTINS {
            let name = format!("{BUILTIN}{}", b.0);
            let w = load(&name, (1920, 1080)).expect(b.0);
            assert!(w.image().width() > 100);
            if b.0.ends_with(".webp") {
                assert!(matches!(w, Wall::Anim { .. }), "{} debe ser animado", b.0);
            }
        }
        assert_eq!(display_name("builtin:dunas.jpg", true), "Dunas");
        assert_eq!(display_name("builtin:dunas.jpg", false), "Dunes");
        assert_eq!(display_name("mio.png", true), "mio.png");
        assert_eq!(own_count(&l), l.len() - BUILTINS.len());
    }

    #[test]
    fn extensiones() {
        assert!(has_image_ext("playa.JPG"));
        assert!(has_image_ext("lluvia.gif"));
        assert!(has_image_ext("x.webp"));
        assert!(!has_image_ext("notas.txt"));
        assert!(!has_image_ext("sin_extension"));
    }

    #[test]
    fn acento_de_imagen() {
        // Mitad naranja intenso, mitad gris: gana el naranja.
        let img = RgbaImage::from_fn(64, 64, |x, _| {
            if x < 32 {
                image::Rgba([240, 120, 30, 255])
            } else {
                image::Rgba([90, 90, 90, 255])
            }
        });
        let (h, _, _) = crate::gfx::to_hsv(accent_from(&img).unwrap());
        assert!((h - 26.0).abs() < 8.0, "tono {h}");
        // Todo gris: sin acento.
        let gris = RgbaImage::from_pixel(32, 32, image::Rgba([120, 120, 120, 255]));
        assert_eq!(accent_from(&gris), None);
    }

    #[test]
    fn reduce_solo_si_sobra() {
        let img = RgbaImage::new(4000, 2000);
        let r = fit(img, (1920, 1080));
        assert_eq!(r.dimensions(), (2160, 1080));
        let img = RgbaImage::new(800, 600);
        assert_eq!(fit(img, (1920, 1080)).dimensions(), (800, 600));
    }
}

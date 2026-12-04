//! Wallpapers: four built into the program plus any you copy to the `wallpapers` folder
//! next to the config (PNG, JPG, BMP, WebP; animated as GIF and WebP).
//!
//! Animations are decoded frame by frame on a thread with a capacity-1 channel: if the
//! UI stops asking for frames (for example, while you play) the thread just waits and uses
//! no extra CPU or memory.

use image::codecs::gif::GifDecoder;
use image::codecs::webp::WebPDecoder;
use image::{imageops, AnimationDecoder, Frame, RgbaImage};
use std::fs::File;
use std::io::{BufRead, BufReader, Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{sync_channel, Receiver};
use std::time::Duration;

const EXTS: [&str; 6] = ["png", "jpg", "jpeg", "bmp", "gif", "webp"];
/// Minimum frame duration (some GIFs declare 0 ms).
const MIN_DELAY: Duration = Duration::from_millis(20);

pub type Rgb = (u8, u8, u8);

/// Prefix in `settings.json` for the built-in wallpapers.
const BUILTIN: &str = "builtin:";

/// Built-in wallpapers: id, file and name (Spanish, English).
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

/// Display name: built-in ones by their name, your own by their file name.
pub fn display_name(name: &str, es: bool) -> String {
    let id = name.strip_prefix(BUILTIN).unwrap_or("");
    match BUILTINS.iter().find(|b| b.0 == id) {
        Some(b) => (if es { b.2 } else { b.3 }).to_string(),
        None => name.to_string(),
    }
}

/// Number of your own wallpapers in the folder (not counting the built-in ones).
pub fn own_count(list: &[String]) -> usize {
    list.iter().filter(|n| !n.starts_with(BUILTIN)).count()
}

/// Where a wallpaper is read from.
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

/// Wallpapers folder (created if missing).
pub fn dir() -> PathBuf {
    let d = crate::platform::config_dir_in_use().join("wallpapers");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Available wallpapers: the built-in ones, then the folder's, in alphabetical order.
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
    /// First frame and the channel the next ones arrive on, with their duration.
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

/// Loads a wallpaper by name (built-in or from the folder). Images larger than
/// `max` are scaled down to avoid using extra memory.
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
    // A still WebP also goes through here: with a single frame it is a still wallpaper.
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
        // The first pass starts at the second frame (the first one is already shown).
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
                    return; // the wallpaper changed or the app exited
                }
                sent += 1;
            }
            if sent == 0 && skip == 0 {
                return; // unreadable file: do not spin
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
/// Scales the image down if it is larger than `max` (keeping the aspect ratio).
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

/// Accent color taken from the wallpaper: the most common hue among colored pixels,
/// with the same saturation and brightness as the Settings colors. `None` if nearly gray.
pub fn accent_from(img: &RgbaImage) -> Option<Rgb> {
    let small = imageops::thumbnail(img, 48, 48);
    let mut bins = [(0.0f32, 0.0f32, 0.0f32); 36]; // weight, sin sum, cos sum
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
    // Merge each bin with its neighbors so a hue is not split between two.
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
    // Very little color in the image: better not to change the accent.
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
    fn built_ins_load() {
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
    fn extensions() {
        assert!(has_image_ext("playa.JPG"));
        assert!(has_image_ext("lluvia.gif"));
        assert!(has_image_ext("x.webp"));
        assert!(!has_image_ext("notas.txt"));
        assert!(!has_image_ext("sin_extension"));
    }

    #[test]
    fn accent_from_image() {
        // Half bright orange, half gray: orange wins.
        let img = RgbaImage::from_fn(64, 64, |x, _| {
            if x < 32 {
                image::Rgba([240, 120, 30, 255])
            } else {
                image::Rgba([90, 90, 90, 255])
            }
        });
        let (h, _, _) = crate::gfx::to_hsv(accent_from(&img).unwrap());
        assert!((h - 26.0).abs() < 8.0, "tono {h}");
        // All gray: no accent.
        let gris = RgbaImage::from_pixel(32, 32, image::Rgba([120, 120, 120, 255]));
        assert_eq!(accent_from(&gris), None);
    }

    #[test]
    fn scales_down_only_when_larger() {
        let img = RgbaImage::new(4000, 2000);
        let r = fit(img, (1920, 1080));
        assert_eq!(r.dimensions(), (2160, 1080));
        let img = RgbaImage::new(800, 600);
        assert_eq!(fit(img, (1920, 1080)).dimensions(), (800, 600));
    }
}

//! Texto con fontdue (Rust puro): se rasteriza una vez a RGBA y se sube como textura.

use fontdue::layout::{CoordinateSystem, Layout, LayoutSettings, TextStyle, WrapStyle};
use fontdue::{Font, FontSettings};

pub struct Fonts {
    pub regular: Font,
    pub bold: Font,
}

fn load_first(bold: bool) -> Result<Font, String> {
    let candidates = crate::platform::font_candidates(bold);
    for path in &candidates {
        if let Ok(bytes) = std::fs::read(path) {
            if let Ok(f) = Font::from_bytes(bytes, FontSettings::default()) {
                return Ok(f);
            }
        }
    }
    Err(format!(
        "No se encontró una fuente{}. Probé:\n{}",
        if bold { " negrita" } else { "" },
        candidates
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    ))
}

impl Fonts {
    pub fn load() -> Result<Self, String> {
        let regular = load_first(false)?;
        let bold = load_first(true).unwrap_or_else(|_| regular.clone());
        Ok(Self { regular, bold })
    }
}

pub struct Raster {
    pub w: u32,
    pub h: u32,
    /// Píxeles RGBA (R, G, B, A en memoria).
    pub rgba: Vec<u8>,
}

/// Rasteriza `text` a `px` píxeles; con `wrap` corta en palabras a ese ancho.
pub fn render(
    font: &Font,
    text: &str,
    px: f32,
    color: (u8, u8, u8),
    wrap: Option<f32>,
) -> Option<Raster> {
    if text.is_empty() || px < 1.0 {
        return None;
    }
    let mut layout = Layout::new(CoordinateSystem::PositiveYDown);
    layout.reset(&LayoutSettings {
        max_width: wrap,
        wrap_style: WrapStyle::Word,
        ..LayoutSettings::default()
    });
    layout.append(&[font], &TextStyle::new(text, px, 0));

    let glyphs = layout.glyphs();
    let w = glyphs
        .iter()
        .map(|g| (g.x + g.width as f32).ceil() as i32)
        .max()?
        .max(1);
    let h = (layout.height().ceil() as i32).max(1);
    let (w, h) = (w as usize, h as usize);
    let mut rgba = vec![0u8; w * h * 4];
    for px_i in rgba.chunks_exact_mut(4) {
        px_i[0] = color.0;
        px_i[1] = color.1;
        px_i[2] = color.2;
    }
    for g in glyphs {
        if g.width == 0 || g.height == 0 {
            continue;
        }
        let (m, coverage) = font.rasterize_config(g.key);
        let (gx, gy) = (g.x.round() as i32, g.y.round() as i32);
        for yy in 0..m.height {
            for xx in 0..m.width {
                let (x, y) = (gx + xx as i32, gy + yy as i32);
                if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
                    continue;
                }
                let a = coverage[yy * m.width + xx];
                let i = (y as usize * w + x as usize) * 4 + 3;
                rgba[i] = rgba[i].max(a);
            }
        }
    }
    Some(Raster {
        w: w as u32,
        h: h as u32,
        rgba,
    })
}

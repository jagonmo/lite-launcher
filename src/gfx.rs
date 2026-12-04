//! Utilidades gráficas en CPU: todo se pre-dibuja una vez en RGBA y luego se sube como
//! textura. Así el GPU solo copia rectángulos (barato) y el CPU descansa.

use image::{imageops, RgbaImage};

/// Distancia con signo a un rectángulo redondeado centrado en el origen (SDF).
fn sdf_round_rect(px: f32, py: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = px.abs() - (hw - r);
    let qy = py.abs() - (hh - r);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

/// Cobertura (0..1) del píxel (x, y) dentro de un rectángulo redondeado w×h con radio r.
fn coverage(x: u32, y: u32, w: u32, h: u32, r: f32) -> f32 {
    let px = x as f32 + 0.5 - w as f32 / 2.0;
    let py = y as f32 + 0.5 - h as f32 / 2.0;
    (0.5 - sdf_round_rect(px, py, w as f32 / 2.0, h as f32 / 2.0, r)).clamp(0.0, 1.0)
}

/// Redondea las esquinas de una imagen (antialiasing incluido).
pub fn round_corners(img: &mut RgbaImage, r: f32) {
    let (w, h) = img.dimensions();
    let r = r.min(w as f32 / 2.0).min(h as f32 / 2.0);
    let ri = r.ceil() as u32 + 1;
    for y in 0..h {
        // Solo las franjas de las esquinas necesitan trabajo.
        let in_band_y = y < ri || y + ri >= h;
        for x in 0..w {
            if !in_band_y && !(x < ri || x + ri >= w) {
                continue;
            }
            if !(in_band_y && (x < ri || x + ri >= w)) {
                continue;
            }
            let c = coverage(x, y, w, h, r);
            let p = img.get_pixel_mut(x, y);
            p[3] = (p[3] as f32 * c).round() as u8;
        }
    }
}

/// Rectángulo redondeado sólido blanco (se tiñe con color_mod).
pub fn round_rect(w: u32, h: u32, r: f32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        image::Rgba([255, 255, 255, (coverage(x, y, w, h, r) * 255.0) as u8])
    })
}

/// Contorno de rectángulo redondeado blanco de grosor `t` (borde de selección).
pub fn round_ring(w: u32, h: u32, r: f32, t: f32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        let px = x as f32 + 0.5 - w as f32 / 2.0;
        let py = y as f32 + 0.5 - h as f32 / 2.0;
        let d = sdf_round_rect(px, py, w as f32 / 2.0, h as f32 / 2.0, r);
        let outer = (0.5 - d).clamp(0.0, 1.0);
        let inner = (0.5 - (d + t)).clamp(0.0, 1.0);
        image::Rgba([255, 255, 255, ((outer - inner) * 255.0) as u8])
    })
}

/// Sombra suave: rectángulo redondeado negro con caída gradual de `blur` px alrededor.
/// La imagen mide (w + 2·blur) × (h + 2·blur).
pub fn shadow(w: u32, h: u32, r: f32, blur: f32, strength: f32) -> RgbaImage {
    let b = blur.ceil() as u32;
    let (tw, th) = (w + 2 * b, h + 2 * b);
    RgbaImage::from_fn(tw, th, |x, y| {
        let px = x as f32 + 0.5 - tw as f32 / 2.0;
        let py = y as f32 + 0.5 - th as f32 / 2.0;
        let d = sdf_round_rect(px, py, w as f32 / 2.0, h as f32 / 2.0, r);
        let t = (1.0 - (d / blur.max(1.0))).clamp(0.0, 1.0);
        let a = t * t * (3.0 - 2.0 * t) * strength; // smoothstep
        image::Rgba([0, 0, 0, (a * 255.0) as u8])
    })
}

/// Círculo blanco con antialiasing.
pub fn circle(d: u32) -> RgbaImage {
    round_rect(d, d, d as f32 / 2.0)
}

/// Escala y recorta para llenar w×h sin deformar (como `object-fit: cover`).
pub fn fill_crop(src: &RgbaImage, w: u32, h: u32, focus_y: f32) -> RgbaImage {
    let (sw, sh) = src.dimensions();
    let scale = (w as f32 / sw as f32).max(h as f32 / sh as f32);
    let (nw, nh) = (
        ((sw as f32 * scale).ceil() as u32).max(w),
        ((sh as f32 * scale).ceil() as u32).max(h),
    );
    let resized = imageops::resize(src, nw, nh, imageops::FilterType::Triangle);
    let x = (nw - w) / 2;
    let y = (((nh - h) as f32) * focus_y.clamp(0.0, 1.0)) as u32;
    imageops::crop_imm(&resized, x, y, w, h).to_image()
}

/// Escala para caber dentro de w×h conservando proporción (logos).
pub fn fit(src: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    let (sw, sh) = src.dimensions();
    let scale = (w as f32 / sw as f32).min(h as f32 / sh as f32).min(1.0);
    let (nw, nh) = (
        ((sw as f32 * scale) as u32).max(1),
        ((sh as f32 * scale) as u32).max(1),
    );
    imageops::resize(src, nw, nh, imageops::FilterType::Triangle)
}

/// Oscurece hacia la izquierda (para leer texto sobre el arte de la tarjeta destacada).
pub fn shade_left(img: &mut RgbaImage, max_alpha: f32) {
    let (w, _) = img.dimensions();
    for (x, _, p) in img.enumerate_pixels_mut() {
        let t = (1.3 - 1.4 * x as f32 / w as f32).clamp(0.0, 1.0) * max_alpha;
        for c in 0..3 {
            p[c] = (p[c] as f32 * (1.0 - t)) as u8;
        }
    }
}

/// Oscurece hacia abajo (texto en la parte inferior de las tarjetas).
pub fn shade_bottom(img: &mut RgbaImage, max_alpha: f32) {
    let (_, h) = img.dimensions();
    for (_, y, p) in img.enumerate_pixels_mut() {
        let t = ((y as f32 / h as f32 - 0.35) / 0.65)
            .clamp(0.0, 1.0)
            .powf(1.2)
            * max_alpha;
        for c in 0..3 {
            p[c] = (p[c] as f32 * (1.0 - t)) as u8;
        }
    }
}

/// Oscurece uniformemente.
pub fn darken(img: &mut RgbaImage, amount: f32) {
    for p in img.pixels_mut() {
        for c in 0..3 {
            p[c] = (p[c] as f32 * (1.0 - amount)) as u8;
        }
    }
}

/// Fondo difuminado: muy pequeño + desenfoque; el GPU lo estira con filtro lineal.
pub fn blurred_background(src: &RgbaImage) -> RgbaImage {
    let small = fill_crop(src, 128, 72, 0.4);
    imageops::blur(&small, 3.0)
}

/// Tarjeta de respaldo cuando no hay arte: degradado con tono derivado del nombre.
pub fn fallback_art(name: &str, w: u32, h: u32) -> RgbaImage {
    let hash = name
        .bytes()
        .fold(2166136261u32, |a, b| (a ^ b as u32).wrapping_mul(16777619));
    let hue = (hash % 360) as f32;
    let top = hsv(hue, 0.55, 0.55);
    let bottom = hsv(hue + 30.0, 0.65, 0.18);
    RgbaImage::from_fn(w, h, |x, y| {
        let t = ((x as f32 / w as f32) * 0.3 + (y as f32 / h as f32) * 0.7).clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| (a as f32 * (1.0 - t) + b as f32 * t) as u8;
        image::Rgba([
            mix(top.0, bottom.0),
            mix(top.1, bottom.1),
            mix(top.2, bottom.2),
            255,
        ])
    })
}

pub fn hsv(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    (
        ((r + m) * 255.0) as u8,
        ((g + m) * 255.0) as u8,
        ((b + m) * 255.0) as u8,
    )
}

/// (r, g, b) -> (tono 0..360, saturación 0..1, valor 0..1)
pub fn to_hsv(c: (u8, u8, u8)) -> (f32, f32, f32) {
    let (r, g, b) = (c.0 as f32 / 255.0, c.1 as f32 / 255.0, c.2 as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, if max == 0.0 { 0.0 } else { d / max }, max)
}

/// Barra con todos los tonos (para el control de tono personalizado).
pub fn hue_bar(w: u32, h: u32) -> RgbaImage {
    let mut img = RgbaImage::from_fn(w, h, |x, _| {
        let (r, g, b) = hsv(x as f32 / w as f32 * 360.0, 0.62, 0.98);
        image::Rgba([r, g, b, 255])
    });
    round_corners(&mut img, h as f32 / 2.0);
    img
}

/// "#5AAAFF" -> (90, 170, 255)
pub fn parse_hex(s: &str) -> Option<(u8, u8, u8)> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn esquinas_transparentes_centro_opaco() {
        let mut img = RgbaImage::from_pixel(40, 30, image::Rgba([200, 100, 50, 255]));
        round_corners(&mut img, 10.0);
        assert_eq!(img.get_pixel(0, 0)[3], 0);
        assert_eq!(img.get_pixel(39, 29)[3], 0);
        assert_eq!(img.get_pixel(20, 15)[3], 255);
        assert_eq!(img.get_pixel(20, 0)[3], 255); // borde recto: intacto
    }

    #[test]
    fn recorte_llena_tamano_exacto() {
        let src = RgbaImage::new(600, 900);
        assert_eq!(fill_crop(&src, 200, 300, 0.5).dimensions(), (200, 300));
        assert_eq!(fill_crop(&src, 300, 100, 0.5).dimensions(), (300, 100));
        let logo = RgbaImage::new(800, 200);
        assert_eq!(fit(&logo, 400, 400).dimensions(), (400, 100));
    }

    #[test]
    fn colores() {
        assert_eq!(parse_hex("#5AAAFF"), Some((90, 170, 255)));
        assert_eq!(parse_hex("5aaaff"), Some((90, 170, 255)));
        assert_eq!(parse_hex("#12"), None);
        assert_eq!(hsv(0.0, 1.0, 1.0), (255, 0, 0));
        let (h, s, v) = to_hsv((90, 170, 255));
        assert!((h - 211.0).abs() < 1.0 && (s - 0.647).abs() < 0.01 && (v - 1.0).abs() < 0.01);
        assert_eq!(to_hsv((0, 0, 0)), (0.0, 0.0, 0.0));
    }
}

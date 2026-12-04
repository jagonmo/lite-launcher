//! Carga de arte en hilos aparte: decodificar JPG/PNG, recortar al tamaño exacto,
//! redondear esquinas y devolver RGBA listo para subir al GPU.

use crate::gfx;
use image::RgbaImage;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Portada vertical de las filas.
    Cover,
    /// Tarjeta grande "Continuar jugando" (arte ancho, oscurecido a la izquierda).
    Feature,
    /// Tarjetas recientes de la derecha.
    Side,
    /// Logo del título (sin recorte).
    Logo,
    /// Fondo difuminado de toda la pantalla.
    Background,
}

pub struct Request {
    pub key: String,
    pub kind: Kind,
    /// Rutas candidatas en orden de preferencia (la primera que se pueda leer gana).
    pub paths: Vec<PathBuf>,
    /// Nombre del juego (para el respaldo generado).
    pub name: String,
    pub w: u32,
    pub h: u32,
    pub radius: f32,
}

pub struct Loaded {
    pub key: String,
    pub img: Option<RgbaImage>,
    /// true si no había arte y se generó un respaldo (hay que dibujar el nombre encima).
    pub fallback: bool,
}

pub struct Loader {
    tx: Sender<Request>,
    pub rx: Receiver<Loaded>,
}

fn decode(paths: &[PathBuf]) -> Option<RgbaImage> {
    paths
        .iter()
        .find_map(|p| image::open(p).ok().map(|i| i.to_rgba8()))
}

fn process(r: &Request) -> Loaded {
    let src = decode(&r.paths);
    let fallback = src.is_none();
    let img = match r.kind {
        Kind::Logo => src.map(|s| gfx::fit(&s, r.w, r.h)),
        Kind::Background => src.map(|s| gfx::blurred_background(&s)),
        Kind::Cover | Kind::Feature | Kind::Side => {
            let mut img = match &src {
                Some(s) => {
                    gfx::fill_crop(s, r.w, r.h, if r.kind == Kind::Cover { 0.5 } else { 0.3 })
                }
                None => gfx::fallback_art(&r.name, r.w, r.h),
            };
            match r.kind {
                Kind::Feature => gfx::shade_left(&mut img, 0.85),
                Kind::Side => {
                    gfx::darken(&mut img, 0.2);
                    gfx::shade_bottom(&mut img, 0.55);
                }
                _ => {
                    if fallback {
                        gfx::shade_bottom(&mut img, 0.4);
                    }
                }
            }
            gfx::round_corners(&mut img, r.radius);
            Some(img)
        }
    };
    Loaded {
        key: r.key.clone(),
        img,
        fallback,
    }
}

impl Loader {
    /// `wake` despierta el bucle de eventos cuando hay algo listo.
    pub fn spawn(workers: usize, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (tx, rx_req) = channel::<Request>();
        let (tx_done, rx) = channel::<Loaded>();
        let rx_req = Arc::new(Mutex::new(rx_req));
        let wake = Arc::new(wake);
        for _ in 0..workers.max(1) {
            let rx_req = Arc::clone(&rx_req);
            let tx_done = tx_done.clone();
            let wake = Arc::clone(&wake);
            std::thread::spawn(move || loop {
                let req = match rx_req.lock() {
                    Ok(guard) => guard.recv(),
                    Err(_) => return,
                };
                let Ok(req) = req else { return };
                if tx_done.send(process(&req)).is_err() {
                    return;
                }
                wake();
            });
        }
        Self { tx, rx }
    }

    pub fn request(&self, r: Request) {
        let _ = self.tx.send(r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respaldo_sin_archivo_y_tamano_exacto() {
        let r = Request {
            key: "k".into(),
            kind: Kind::Cover,
            paths: vec![PathBuf::from("/no/existe.jpg")],
            name: "Hades".into(),
            w: 100,
            h: 150,
            radius: 10.0,
        };
        let l = process(&r);
        assert!(l.fallback);
        let img = l.img.unwrap();
        assert_eq!(img.dimensions(), (100, 150));
        assert_eq!(img.get_pixel(0, 0)[3], 0); // esquina redondeada
    }

    #[test]
    fn decodifica_png_real() {
        let dir = std::env::temp_dir().join(format!("ll_art_png_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("hero.png");
        RgbaImage::from_pixel(400, 200, image::Rgba([10, 200, 30, 255]))
            .save(&p)
            .unwrap();
        let l = process(&Request {
            key: "k".into(),
            kind: Kind::Side,
            paths: vec![PathBuf::from("/no/existe.jpg"), p],
            name: "x".into(),
            w: 120,
            h: 40,
            radius: 6.0,
        });
        assert!(!l.fallback);
        assert_eq!(l.img.unwrap().dimensions(), (120, 40));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

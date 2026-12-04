//! Sonido del "latido" de la pluma: WAV PCM 16 bit incrustado, reproducido con la cola de
//! audio de SDL (sin dependencias extra).

use sdl2::audio::{AudioQueue, AudioSpecDesired};

pub const LATIDO: &[u8] = include_bytes!("../assets/latido.wav");

pub struct Wav {
    pub rate: i32,
    pub channels: u8,
    pub samples: Vec<i16>,
}

/// Lector mínimo de WAV PCM 16 bit (busca los bloques `fmt ` y `data`).
pub fn parse_wav(b: &[u8]) -> Option<Wav> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return None;
    }
    let (mut rate, mut channels, mut bits) = (0i32, 0u8, 0u16);
    let mut i = 12;
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let len = u32::from_le_bytes(b[i + 4..i + 8].try_into().ok()?) as usize;
        let body = b.get(i + 8..(i + 8 + len).min(b.len()))?;
        if id == b"fmt " && body.len() >= 16 {
            channels = u16::from_le_bytes([body[2], body[3]]) as u8;
            rate = u32::from_le_bytes(body[4..8].try_into().ok()?) as i32;
            bits = u16::from_le_bytes([body[14], body[15]]);
        } else if id == b"data" {
            if bits != 16 || channels == 0 {
                return None;
            }
            let samples = body
                .chunks_exact(2)
                .map(|c| i16::from_le_bytes([c[0], c[1]]))
                .collect();
            return Some(Wav {
                rate,
                channels,
                samples,
            });
        }
        i += 8 + len + (len & 1);
    }
    None
}

/// Reproduce el sonido; hay que conservar el valor devuelto mientras suena.
pub fn play(audio: &sdl2::AudioSubsystem, wav: &Wav) -> Option<AudioQueue<i16>> {
    let spec = AudioSpecDesired {
        freq: Some(wav.rate),
        channels: Some(wav.channels),
        samples: None,
    };
    let q: AudioQueue<i16> = audio.open_queue(None, &spec).ok()?;
    q.queue_audio(&wav.samples).ok()?;
    q.resume();
    Some(q)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latido_incrustado_es_valido() {
        let w = parse_wav(LATIDO).expect("wav válido");
        assert_eq!((w.rate, w.channels), (32000, 1));
        let secs = w.samples.len() as f32 / w.rate as f32;
        assert!((2.0..2.5).contains(&secs), "dura {secs}s");
        assert!(w.samples.iter().any(|s| s.unsigned_abs() > 1000)); // no es silencio
    }

    #[test]
    fn rechaza_basura() {
        assert!(parse_wav(b"hola").is_none());
        assert!(parse_wav(b"RIFF\0\0\0\0WAVEdata\x04\0\0\0\x01\x02\x03\x04").is_none());
        // sin fmt
    }
}

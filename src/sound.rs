//! Sounds, played with SDL's audio queue (no extra dependencies): the embedded
//! "heartbeat" WAV and the short navigation ticks, which are synthesized.

use sdl2::audio::{AudioQueue, AudioSpecDesired};

pub const HEARTBEAT: &[u8] = include_bytes!("../assets/heartbeat.wav");
/// A keyboard switch, for the cartridge that goes in when a game starts.
/// Recording from kbsim: see `assets/cartridge.LICENSE.txt`.
pub const CARTRIDGE: &[u8] = include_bytes!("../assets/cartridge.wav");

pub struct Wav {
    pub rate: i32,
    pub channels: u8,
    pub samples: Vec<i16>,
}

/// Minimal 16-bit PCM WAV reader (looks for the `fmt ` and `data` chunks).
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

/// Plays the sound; the returned value must be kept alive while it plays.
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

pub const TICK_RATE: i32 = 48000;

/// A soft, very short tap: a sine that starts almost at once and dies away.
pub fn tick(freq: f32, ms: u32, volume: f32) -> Wav {
    let n = (TICK_RATE as u32 * ms / 1000) as usize;
    let attack = TICK_RATE as f32 * 0.002;
    let samples = (0..n)
        .map(|i| {
            let t = i as f32 / TICK_RATE as f32;
            let fade = 1.0 - i as f32 / n as f32;
            let env = (i as f32 / attack).min(1.0) * fade * fade;
            let wave = (std::f32::consts::TAU * freq * t).sin();
            (wave * env * volume * f32::from(i16::MAX)) as i16
        })
        .collect();
    Wav {
        rate: TICK_RATE,
        channels: 1,
        samples,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_heartbeat_is_valid() {
        let w = parse_wav(HEARTBEAT).expect("valid wav");
        assert_eq!((w.rate, w.channels), (32000, 1));
        let secs = w.samples.len() as f32 / w.rate as f32;
        assert!((2.0..2.5).contains(&secs), "dura {secs}s");
        assert!(w.samples.iter().any(|s| s.unsigned_abs() > 1000)); // not silence
    }

    #[test]
    fn ticks_are_short_soft_and_end_in_silence() {
        let w = tick(700.0, 30, 0.2);
        assert_eq!(w.samples.len(), 1440);
        let peak = w.samples.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!((1000..7000).contains(&peak), "peak {peak}");
        assert_eq!(w.samples[0], 0);
        assert!(w.samples[w.samples.len() - 1].unsigned_abs() < 20);
    }

    #[test]
    fn embedded_cartridge_is_short() {
        let w = parse_wav(CARTRIDGE).expect("valid wav");
        assert_eq!((w.rate, w.channels), (32000, 1));
        assert!(w.samples.len() < w.rate as usize / 4);
        assert!(w.samples.iter().any(|s| s.unsigned_abs() > 1000));
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_wav(b"hola").is_none());
        assert!(parse_wav(b"RIFF\0\0\0\0WAVEdata\x04\0\0\0\x01\x02\x03\x04").is_none());
        // no fmt
    }
}

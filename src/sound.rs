//! The sound of a cable put in or taken out: two short notes made here, or the user's own file.

use std::sync::OnceLock;

use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_MEMORY, SND_NODEFAULT};
use windows::core::{HSTRING, PCWSTR};

const RATE: u32 = 44_100;

/// A WAV of notes (Hz) one after another, each ringing out.
fn chime(notes: [f32; 2]) -> Vec<u8> {
    let each = RATE as usize * 9 / 100;
    let all = each * 3;
    let mut wave = vec![0.0f32; all];
    for (n, hz) in notes.into_iter().enumerate() {
        for (i, s) in wave.iter_mut().skip(n * each).enumerate() {
            let t = i as f32 / RATE as f32;
            let rise = (t / 0.006).min(1.0);
            let turn = std::f32::consts::TAU * hz * t;
            *s += rise * (-t * 16.0).exp() * (turn.sin() + 0.25 * (2.0 * turn).sin()) * 0.22;
        }
    }
    let data = (all * 2) as u32;
    let mut out = Vec::with_capacity(44 + all * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&[1, 0, 1, 0]);
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&[2, 0, 16, 0]);
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for (i, s) in wave.into_iter().enumerate() {
        // No click at the end.
        let fade = ((all - i) as f32 / 400.0).min(1.0);
        out.extend_from_slice(&(((s * fade).clamp(-1.0, 1.0) * 32_767.0).round() as i16).to_le_bytes());
    }
    out
}

pub fn cable(plugged: bool, file: &str) {
    // (kept for as long as the program runs: Windows plays it after this returns)
    static UP: OnceLock<Vec<u8>> = OnceLock::new();
    static DOWN: OnceLock<Vec<u8>> = OnceLock::new();
    let _ = unsafe {
        if file.is_empty() {
            let wav = if plugged { UP.get_or_init(|| chime([784.0, 1175.0])) } else { DOWN.get_or_init(|| chime([988.0, 659.0])) };
            PlaySoundW(PCWSTR(wav.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT)
        } else {
            PlaySoundW(&HSTRING::from(file), None, SND_FILENAME | SND_ASYNC | SND_NODEFAULT)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chime_is_a_short_wav() {
        let w = chime([784.0, 1175.0]);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(w.len(), 44 + u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize);
        assert!(w.len() < RATE as usize);
        let loudest = w[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap();
        assert!((3_000..20_000).contains(&loudest), "{loudest}");
    }
}

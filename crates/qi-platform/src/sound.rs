//! Embedded custom sound effects from `assets/sounds/` played via Win32 `PlaySoundW` (`SND_MEMORY | SND_ASYNC`).
//! Includes a 3-second cooldown on notification chimes so stacked alerts don't spam.
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

const WAV_AI_DONE: &[u8] = include_bytes!("../../../assets/sounds/ai-xong.wav");
const WAV_CONNECT: &[u8] = include_bytes!("../../../assets/sounds/ket-noi.wav");
const WAV_ERROR: &[u8] = include_bytes!("../../../assets/sounds/loi.wav");
const WAV_NOTIFY: &[u8] = include_bytes!("../../../assets/sounds/thong-bao.wav");
const WAV_DRINK: &[u8] = include_bytes!("../../../assets/sounds/uong-nuoc.wav");

#[derive(Debug, Clone, Copy)]
pub enum Sfx {
    Peek,
    Open,
    Close,
    Click,
    Notify,
    AiDone,
    Connect,
    Error,
    Pet,
    Drink,
}

fn synth_soft_tick(freq: f32, dur_secs: f32, vol: f32) -> Vec<u8> {
    let sr: u32 = 22_050;
    let count = (sr as f32 * dur_secs) as usize;
    let mut samples: Vec<i16> = Vec::with_capacity(count);
    for i in 0..count {
        let t = i as f32 / sr as f32;
        let p = i as f32 / count.max(1) as f32;
        let env = (p / 0.1).min(1.0) * (1.0 - p).powf(2.4) * vol;
        let sig = (t * freq * std::f32::consts::TAU).sin();
        samples.push((sig * env * 32_767.0).clamp(-32_767.0, 32_767.0) as i16);
    }
    let data_bytes = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&sr.to_le_bytes());
    wav.extend_from_slice(&(sr * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

struct MicroBank {
    peek: Vec<u8>,
    open: Vec<u8>,
    close: Vec<u8>,
    click: Vec<u8>,
}

fn micro_bank() -> &'static MicroBank {
    static B: OnceLock<MicroBank> = OnceLock::new();
    B.get_or_init(|| MicroBank {
        peek: synth_soft_tick(784.0, 0.04, 0.08),
        open: synth_soft_tick(659.25, 0.055, 0.10),
        close: synth_soft_tick(440.0, 0.05, 0.08),
        click: synth_soft_tick(1046.5, 0.025, 0.07),
    })
}

fn allow_notify_chime() -> bool {
    static LAST: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
    let lock = LAST.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        let now = Instant::now();
        if let Some(prev) = *guard {
            if now.duration_since(prev) < Duration::from_secs(3) {
                return false;
            }
        }
        *guard = Some(now);
    }
    true
}

pub fn play(sfx: Sfx) {
    let bytes: &[u8] = match sfx {
        Sfx::Notify => {
            if !allow_notify_chime() {
                return;
            }
            WAV_NOTIFY
        }
        Sfx::AiDone => WAV_AI_DONE,
        Sfx::Connect => WAV_CONNECT,
        Sfx::Error => WAV_ERROR,
        Sfx::Drink | Sfx::Pet => WAV_DRINK,
        Sfx::Peek => &micro_bank().peek,
        Sfx::Open => &micro_bank().open,
        Sfx::Close => &micro_bank().close,
        Sfx::Click => &micro_bank().click,
    };
    unsafe {
        let _ = PlaySoundW(
            PCWSTR(bytes.as_ptr() as *const u16),
            None,
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

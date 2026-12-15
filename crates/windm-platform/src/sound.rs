use std::sync::OnceLock;

/// Synthesize a crisp dual-tone chime (587.33 Hz -> 880 Hz, matching the HTML prototype)
/// as an in-memory 16-bit PCM WAV buffer and play asynchronously via Win32 `PlaySoundW`.
pub fn play_completion_chime() {
    static WAV_DATA: OnceLock<Vec<u8>> = OnceLock::new();
    let wav = WAV_DATA.get_or_init(build_chime_wav);

    #[cfg(windows)]
    {
        use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
        use windows::core::PCWSTR;

        unsafe {
            let _ = PlaySoundW(
                PCWSTR(wav.as_ptr() as *const u16),
                None,
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            );
        }
    }

    #[cfg(not(windows))]
    {
        let _ = wav;
    }
}

fn build_chime_wav() -> Vec<u8> {
    const SAMPLE_RATE: u32 = 22_050;
    const DURATION_SEC: f32 = 0.42;
    let num_samples = (SAMPLE_RATE as f32 * DURATION_SEC) as usize;
    let data_bytes = (num_samples * 2) as u32;

    let mut buf = Vec::with_capacity(44 + data_bytes as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    buf.extend_from_slice(&1u16.to_le_bytes()); // Mono
    buf.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    buf.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // Byte rate
    buf.extend_from_slice(&2u16.to_le_bytes()); // Block align
    buf.extend_from_slice(&16u16.to_le_bytes()); // Bits per sample
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());

    let notes = [(587.33_f32, 0.0_f32, 0.28_f32), (880.0_f32, 0.11_f32, 0.30_f32)];
    for i in 0..num_samples {
        let t = i as f32 / SAMPLE_RATE as f32;
        let mut sample = 0.0_f32;
        for &(freq, start, len) in &notes {
            if t >= start && t <= start + len {
                let local_t = t - start;
                let env = if local_t < 0.015 {
                    local_t / 0.015
                } else {
                    (-local_t * 9.5).exp()
                };
                sample += (2.0 * std::f32::consts::PI * freq * local_t).sin() * env * 0.22;
            }
        }
        let pcm = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        buf.extend_from_slice(&pcm.to_le_bytes());
    }

    buf
}

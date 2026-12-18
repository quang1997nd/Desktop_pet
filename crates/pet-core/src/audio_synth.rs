use std::f32::consts::TAU;
use std::sync::OnceLock;

static PURR_WAV: OnceLock<Vec<u8>> = OnceLock::new();
static BARK_WAV: OnceLock<Vec<u8>> = OnceLock::new();

fn encode_pcm_wav(rate: u32, samples: &[i16]) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

/// Synthesize a 1-second 22050 Hz 16-bit mono PCM WAV purring sound.
pub fn purr_wav() -> &'static [u8] {
    PURR_WAV
        .get_or_init(|| {
            let rate: u32 = 22050;
            let count = rate as usize;
            let mut samples = Vec::with_capacity(count);
            let inv_rate = 1.0 / rate as f32;
            for i in 0..count {
                let t = i as f32 * inv_rate;
                let pulse = (0.5 + 0.5 * (TAU * 26.0 * t).sin()).powi(3);
                let signal = pulse * ((TAU * 91.0 * t).sin() + 0.3 * (TAU * 182.0 * t).sin());
                let envelope = (std::f32::consts::PI * t).sin().powi(2);
                let sample = (signal * envelope * 4500.0).clamp(-32768.0, 32767.0) as i16;
                samples.push(sample);
            }
            encode_pcm_wav(rate, &samples)
        })
        .as_slice()
}

/// Synthesize a short, playful two-syllable Corgi bark (0.28s, 22050 Hz mono PCM WAV).
pub fn bark_wav() -> &'static [u8] {
    BARK_WAV
        .get_or_init(|| {
            let rate: u32 = 22050;
            let total_secs = 0.28f32;
            let count = (rate as f32 * total_secs) as usize;
            let mut samples = Vec::with_capacity(count);
            let inv_rate = 1.0 / rate as f32;
            let mut phase = 0.0f32;
            for i in 0..count {
                let t = i as f32 * inv_rate;
                let (local, dur, start_f, end_f) = if t < 0.11 {
                    (t, 0.11, 520.0f32, 230.0f32)
                } else if t >= 0.14 && t < 0.27 {
                    (t - 0.14, 0.13, 560.0f32, 210.0f32)
                } else {
                    (0.0, 1.0, 0.0, 0.0)
                };
                if dur == 1.0 {
                    samples.push(0);
                    continue;
                }
                let u = (local / dur).clamp(0.0, 1.0);
                let freq = start_f + (end_f - start_f) * u.powf(0.65);
                phase += TAU * freq * inv_rate;
                let env = (u / 0.12).min(1.0) * (1.0 - u).powf(1.4);
                let wave = 0.68 * phase.sin() + 0.25 * (phase * 2.0).sin() + 0.12 * (phase * 3.0).sin();
                let sample = (wave * env * 8500.0).clamp(-32768.0, 32767.0) as i16;
                samples.push(sample);
            }
            encode_pcm_wav(rate, &samples)
        })
        .as_slice()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_wav_header_and_length() {
        let wav = purr_wav();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(wav.len(), 44 + 22050 * 2);

        let bark = bark_wav();
        assert_eq!(&bark[0..4], b"RIFF");
        assert_eq!(&bark[8..12], b"WAVE");
        assert_eq!(&bark[36..40], b"data");
        assert!(bark.len() > 44 + 5000);
        assert!(bark[44..].iter().any(|&b| b != 0));
    }
}

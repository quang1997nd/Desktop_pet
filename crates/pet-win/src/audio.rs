use pet_platform::AudioOut;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows::core::PCWSTR;

pub struct WinAudioOut;

impl AudioOut for WinAudioOut {
    fn play_wav_memory(&self, wav_bytes: &'static [u8]) {
        unsafe {
            let _ = PlaySoundW(
                PCWSTR(wav_bytes.as_ptr() as *const u16),
                None,
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            );
        }
    }
}

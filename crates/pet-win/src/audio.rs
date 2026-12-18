use std::cell::{Cell, RefCell};
use std::io::Cursor;

use pet_platform::AudioOut;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Source};

struct RodioState {
    _stream: OutputStream,
    handle: OutputStreamHandle,
}

pub struct WinAudioOut {
    state: RefCell<Option<RodioState>>,
    init_attempted: Cell<bool>,
}

impl WinAudioOut {
    pub fn new() -> Self {
        Self {
            state: RefCell::new(None),
            init_attempted: Cell::new(false),
        }
    }

    fn ensure_stream(&self) -> bool {
        if self.state.borrow().is_some() {
            return true;
        }
        if self.init_attempted.replace(true) {
            return false;
        }
        if let Ok((_stream, handle)) = OutputStream::try_default() {
            *self.state.borrow_mut() = Some(RodioState { _stream, handle });
            return true;
        }
        false
    }
}

impl Default for WinAudioOut {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioOut for WinAudioOut {
    fn play_wav_memory(&self, wav_bytes: &'static [u8]) {
        if !self.ensure_stream() {
            return;
        }
        let Ok(source) = Decoder::new_wav(Cursor::new(wav_bytes)) else {
            return;
        };
        if let Some(st) = self.state.borrow().as_ref() {
            let _ = st.handle.play_raw(source.convert_samples());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pet_core::audio_synth::{bark_wav, purr_wav};

    #[test]
    fn rodio_decodes_purr_and_bark_wavs() {
        assert!(Decoder::new_wav(Cursor::new(purr_wav())).is_ok());
        assert!(Decoder::new_wav(Cursor::new(bark_wav())).is_ok());
    }
}

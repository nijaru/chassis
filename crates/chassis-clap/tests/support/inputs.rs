//! Two-port test host. At the pinned Clack revision, building the second
//! channel table borrows the entire pointer vector again, invalidating the
//! first table under Stacked Borrows even when capacity was reserved.

use clack_host::prelude::*;
use clap_sys::audio_buffer::clap_audio_buffer;

pub struct StereoInputs {
    main: AudioPorts,
    sidechain: AudioPorts,
    descriptors: Option<[clap_audio_buffer; 2]>,
}

impl StereoInputs {
    pub fn new() -> Self {
        Self {
            main: AudioPorts::with_capacity(2, 1),
            sidechain: AudioPorts::with_capacity(2, 1),
            descriptors: None,
        }
    }

    pub fn with_input_buffers<'a, I32, I64>(
        &'a mut self,
        [main, sidechain]: [AudioPortBuffer<I32, I64>; 2],
    ) -> InputAudioBuffers<'a>
    where
        I32: IntoIterator<Item = InputChannel<'a, f32>>,
        I64: IntoIterator<Item = InputChannel<'a, f64>>,
    {
        let main = self.main.with_input_buffers([main]);
        let sidechain = self.sidechain.with_input_buffers([sidechain]);
        let frames = main
            .frames_count()
            .unwrap()
            .min(sidechain.frames_count().unwrap());
        let descriptors = self
            .descriptors
            .insert([main.as_raw_buffers()[0], sidechain.as_raw_buffers()[0]]);
        // SAFETY: only the descriptors are copied. The separate channel tables
        // and their samples stay borrowed for 'a, and the shorter port bounds
        // every channel. Neither table can be rebuilt during that borrow.
        #[allow(unsafe_code)]
        unsafe {
            InputAudioBuffers::from_raw_buffers(descriptors, frames)
        }
    }
}

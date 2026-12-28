//! Copy into src/main.rs with only chassis-dsp as a dependency.

use chassis_dsp::dynamics::{Compressor, CompressorError};

const EDIT: usize = 241;

fn main() -> Result<(), CompressorError> {
    // A right-channel peak followed by 720 quiet, left-led frames.
    let mut audio = [[0.01, -0.005]; 721];
    audio[0] = [0.05, -1.0];
    let mut reference = audio;

    let mut compressor = Compressor::new(48_000.0, -20.0, 2.0, 0.0, 10.0)?;
    let mut frame_processor = compressor.clone();

    // Split only the block containing the edit. Keep the same detector throughout.
    let mut start = 0;
    for size in [64, 128, 96, 256, 177] {
        let end = start + size;
        let block = &mut audio[start..end];
        if (start..end).contains(&EDIT) {
            let (before, after) = block.split_at_mut(EDIT - start);
            compressor.process_stereo_block(before);
            compressor.set_threshold_db(-46.0)?;
            compressor.process_stereo_block(after);
        } else {
            compressor.process_stereo_block(block);
        }
        start = end;
    }
    assert_eq!(start, audio.len());

    for (i, frame) in reference.iter_mut().enumerate() {
        if i == EDIT {
            frame_processor.set_threshold_db(-46.0)?;
        }
        *frame = frame_processor.process_stereo(*frame);
        assert_eq!(audio[i].map(f64::to_bits), frame.map(f64::to_bits));
    }

    // At the edit, 10 dB of reduction has decayed for half a time constant.
    // One time constant later the detector has moved toward 3 dB, not reset.
    let expected_db = 3.0 + (10.0 * (-0.5_f64).exp() - 3.0) * (-1.0_f64).exp();
    let reduction_db = compressor.gain_reduction_db();
    let from_audio_db = -20.0 * (audio[720][0] / 0.01).log10();
    assert!((reduction_db - from_audio_db).abs() < 1e-11);
    assert!((reduction_db - expected_db).abs() < 1e-11);
    println!("Stereo frames matched; final reduction {reduction_db:.6} dB.");
    // Both channels are now silent, so no output/input ratio is available.
    compressor.process_stereo_block(&mut [[0.0; 2]; 240]);
    let released_db = compressor.gain_reduction_db();
    assert!((released_db - expected_db * (-0.5_f64).exp()).abs() < 1e-11);
    println!("After 5 ms of silence: {released_db:.6} dB.");
    Ok(())
}

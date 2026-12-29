//! Copy into src/main.rs with only chassis-dsp as a dependency.

use chassis_dsp::{
    dynamics::{Compressor, CompressorError},
    gain::reduction_db,
    response::{Settling, StepCrossing, settling, step_crossing},
};

const EDIT: usize = 241;

fn main() -> Result<(), CompressorError> {
    // A right-channel peak followed by 720 quiet, left-led frames.
    let mut audio = [[0.01, -0.005]; 721];
    audio[0] = [0.05, -1.0];
    let dry = audio;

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

    // The left channel is nonzero throughout. Recover each applied gain from
    // the aligned audio alone, then check it against a separate detector.
    let mut measured = [0.; 721];
    let mut detector = [0.; 721];
    for (i, frame) in dry.into_iter().enumerate() {
        measured[i] = reduction_db(frame[0], audio[i][0]).unwrap();
        if i == EDIT {
            frame_processor.set_threshold_db(-46.0)?;
        }
        let reference = frame_processor.process_stereo(frame);
        assert_eq!(audio[i].map(f64::to_bits), reference.map(f64::to_bits));
        detector[i] = frame_processor.gain_reduction_db();
        assert!((measured[i] - detector[i]).abs() < 1e-11);
    }

    // At the edit, 10 dB of reduction has decayed for half a time constant.
    // One time constant later the detector has moved toward 3 dB, not reset.
    let expected_db = 3.0 + (10.0 * (-0.5_f64).exp() - 3.0) * (-1.0_f64).exp();
    let target_db = compressor.target_reduction_db(-40.).unwrap();
    assert!((target_db - 3.).abs() < 1e-11);
    for capture in [&measured, &detector] {
        let initial_db = capture[EDIT - 1];
        let release = &capture[EDIT..];
        // Half the gap closes after ln(2) times 480 frames, between 332 and 333.
        assert_eq!(
            step_crossing(release, initial_db, 3., 0.5),
            Some(StepCrossing::Reached(333))
        );
        // Only the final 50 frames are within 1.25 dB of the target.
        assert_eq!(
            settling(release, 3., 1.25, 50),
            Some(Settling::FromFrame(431))
        );
        assert_eq!(settling(release, 3., 1.25, 51), Some(Settling::NotObserved));
    }
    let reduction_db = compressor.gain_reduction_db();
    assert!((reduction_db - measured[720]).abs() < 1e-11);
    assert!((reduction_db - expected_db).abs() < 1e-11);
    println!(
        "Stereo frames matched; target {target_db:.6} dB, final reduction {reduction_db:.6} dB."
    );
    // Both channels are now silent, so no output/input ratio is available.
    compressor.process_stereo_block(&mut [[0.0; 2]; 240]);
    let released_db = compressor.gain_reduction_db();
    assert!((released_db - expected_db * (-0.5_f64).exp()).abs() < 1e-11);
    println!("After 5 ms of silence: {released_db:.6} dB.");
    // Duck a separate stereo signal. The sidechain alone drives the detector.
    let mut duck = Compressor::new(48_000., -20., 2., 0., 10.)?;
    let mut program = [[0.5, -0.25]; 241];
    let mut key = [[0.; 2]; 241];
    key[0][1] = -1.;
    for (frame, sidechain) in program.iter_mut().zip(key) {
        let gain = duck.next_stereo_gain(sidechain);
        *frame = frame.map(|sample| sample * gain);
    }
    let expected_gain = 10_f64.powf(-10. * (-0.5_f64).exp() / 20.);
    assert!((program[240][0] - 0.5 * expected_gain).abs() < 1e-11);
    assert!((program[240][1] + 0.25 * expected_gain).abs() < 1e-11);
    println!(
        "After 5 ms of silent key: {:.6} dB.",
        duck.gain_reduction_db()
    );
    Ok(())
}

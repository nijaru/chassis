//! Exact frame scheduling for live scalar transitions.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::smooth::{LinearRamp, SmoothError};
use heap::HeapProbe;

#[test]
fn zero_jumps_one_waits_and_completed_ramps_hold_target_bits() {
    let mut ramp = LinearRamp::new(-0.).unwrap();
    assert_eq!(ramp.advance().to_bits(), (-0_f64).to_bits());
    ramp.set_target(1., 0).unwrap();
    assert_eq!(ramp.remaining(), 0);
    assert_eq!(ramp.value().to_bits(), 1_f64.to_bits());
    ramp.set_target(-0., 1).unwrap();
    assert_eq!(ramp.advance_by(0).to_bits(), 1_f64.to_bits());
    assert_eq!(ramp.remaining(), 1);
    assert_eq!(ramp.advance().to_bits(), (-0_f64).to_bits());
    assert_eq!(ramp.remaining(), 0);
    assert_eq!(ramp.advance_by(u64::MAX).to_bits(), (-0_f64).to_bits());
    ramp.set_target(1., 50).unwrap();
    ramp.set_target(-2., 0).unwrap();
    assert_eq!(ramp.advance().to_bits(), (-2_f64).to_bits());
}

#[test]
fn retargeting_and_reversal_start_at_the_last_emitted_value() {
    let mut ramp = LinearRamp::new(0.).unwrap();
    ramp.set_target(1., 8).unwrap();
    assert_eq!(ramp.advance_by(3).to_bits(), 0.375_f64.to_bits());
    ramp.set_target(-0.375, 3).unwrap();
    assert_eq!(ramp.value().to_bits(), 0.375_f64.to_bits());
    for expected in [0.125_f64, -0.125, -0.375, -0.375] {
        assert_eq!(ramp.advance().to_bits(), expected.to_bits());
    }
    ramp.set_target(-0.375, 19).unwrap();
    assert_eq!(ramp.advance().to_bits(), (-0.375_f64).to_bits());
    assert_eq!(ramp.remaining(), 18);
}

#[test]
fn skipped_frames_match_scalar_updates_and_integer_weighted_reference() {
    let guard = HeapProbe::start();
    for n in 1..=257_u32 {
        let mut ramp = LinearRamp::new(-3.).unwrap();
        ramp.set_target(7., u64::from(n)).unwrap();
        let start = ramp.clone();
        for i in 1..=n {
            let expected = (7. * f64::from(i) - 3. * f64::from(n - i)) / f64::from(n);
            let actual = ramp.advance();
            assert!((actual - expected).abs() < 1e-15);
            assert_eq!(ramp.remaining(), u64::from(n - i));
            assert_eq!(
                start.clone().advance_by(u64::from(i)).to_bits(),
                actual.to_bits()
            );
        }
    }
    guard.assert_empty();
}

#[test]
fn long_fades_keep_the_final_interior_sample_and_opposite_extremes_stay_finite() {
    let mut ramp = LinearRamp::new(1.).unwrap();
    ramp.set_target(0., u64::MAX).unwrap();
    assert_eq!(
        ramp.advance_by(u64::MAX - 1).to_bits(),
        2_f64.powi(-64).to_bits()
    );
    assert_eq!(ramp.remaining(), 1);
    assert_eq!(ramp.advance().to_bits(), 0);
    for start in [f64::MAX, -f64::MAX] {
        ramp.set_target(start, 0).unwrap();
        ramp.set_target(-start, 4).unwrap();
        for expected in [start / 2., 0., -start / 2., -start] {
            let value = ramp.advance();
            assert!(value.is_finite());
            assert!(((value - expected) / f64::MAX).abs() < f64::EPSILON);
        }
    }
}

#[test]
fn bad_edits_preserve_the_pending_fade() {
    let guard = HeapProbe::start();
    let mut ramp = LinearRamp::new(1.).unwrap();
    ramp.set_target(0., 13).unwrap();
    let mut reference = ramp.clone();
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            LinearRamp::new(bad).unwrap_err(),
            SmoothError::NonFiniteValue
        );
        for frames in [0, u64::MAX] {
            assert_eq!(
                ramp.set_target(bad, frames),
                Err(SmoothError::NonFiniteValue)
            );
            assert_eq!(ramp.remaining(), reference.remaining());
            assert_eq!(ramp.advance().to_bits(), reference.advance().to_bits());
        }
    }
    guard.assert_empty();
}

#[test]
fn linked_stereo_reaches_silence_on_the_same_frame_across_all_splits() {
    let guard = HeapProbe::start();
    for split in 0..=137 {
        let mut audio = [[0.5, -0.25]; 137];
        let mut gain = LinearRamp::new(1.).unwrap();
        gain.set_target(0., 128).unwrap();
        let (first, second) = audio.split_at_mut(split);
        for block in [first, second] {
            for frame in block {
                let g = gain.advance();
                *frame = frame.map(|v| v * g);
            }
        }
        for (n, frame) in (1_u32..).zip(audio) {
            let expected = f64::from(128_u32.saturating_sub(n)) / 128.;
            assert_eq!(
                frame.map(f64::to_bits),
                [0.5 * expected, -0.25 * expected].map(f64::to_bits)
            );
        }
    }
    guard.assert_empty();
}

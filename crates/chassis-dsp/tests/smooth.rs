//! Control timing, retargeting and stereo traversal independent of a runtime.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    dynamics::Compressor,
    smooth::{OnePole, SmoothError},
};
use heap::HeapProbe;

#[test]
fn step_matches_elapsed_time_from_the_first_frame() {
    for rate in [1000., 1234.5678, 44_100., 48_000., 96_000., 768_000.] {
        for ms in [0.5, 10., 60_000.] {
            let mut control = OnePole::new(rate, ms, -0.5).unwrap();
            assert_eq!(control.value().to_bits(), (-0.5_f64).to_bits());
            for n in 1..=8192 {
                let actual = control.advance(1.5).unwrap();
                let expected = 1.5 - 2. * (-1000. * f64::from(n) / (rate * ms)).exp();
                assert!(
                    (actual - expected).abs() < 5e-14,
                    "rate={rate} ms={ms} n={n}"
                );
            }
        }
    }
}

#[test]
fn interrupted_targets_start_at_the_current_value_and_reset_is_immediate() {
    // Half the remaining distance per frame.
    let mut control = OnePole::new(1000., 1. / 2_f64.ln(), 0.).unwrap();
    for (target, expected) in [(1., 0.5), (1., 0.75), (-1., -0.125), (0., -0.0625)] {
        assert!((control.advance(target).unwrap() - expected).abs() < 1e-15);
    }
    control.reset(3.).unwrap();
    assert_eq!(control.value().to_bits(), 3_f64.to_bits());
    assert!((control.advance(-1.).unwrap() - 1.).abs() < 1e-15);
}

#[test]
fn stereo_gain_is_advanced_once_per_frame_at_every_partition() {
    let input = [[0.5, -0.25]; 257];
    let target = |i| if i < 73 { 0. } else { 0.75 };
    let guard = HeapProbe::start();
    let mut control = OnePole::new(48_000., 5., 1.).unwrap();
    let mut reference = input;
    for (i, frame) in reference.iter_mut().enumerate() {
        let gain = control.advance(target(i)).unwrap();
        *frame = frame.map(|v| v * gain);
    }
    let at_edit = (-73_f64 / 240.).exp();
    let last = 0.75 + (at_edit - 0.75) * (-184_f64 / 240.).exp();
    assert!((reference[256][0] - last * 0.5).abs() < 1e-14);
    assert!((reference[256][1] + last * 0.25).abs() < 1e-14);
    for split in 0..=input.len() {
        control.reset(1.).unwrap();
        let mut audio = input;
        for range in [0..split, split..audio.len()] {
            for i in range {
                let gain = control.advance(target(i)).unwrap();
                audio[i][0] *= gain;
                audio[i][1] *= gain;
            }
        }
        for (frame, expected) in audio.iter().zip(reference) {
            assert_eq!(frame.map(f64::to_bits), expected.map(f64::to_bits));
        }
    }
    guard.assert_empty();
}

#[test]
fn immediate_constant_and_extreme_values_stay_finite() {
    let max = f64::MAX;
    for ms in [0., f64::from_bits(1)] {
        let mut control = OnePole::new(48_000., ms, max).unwrap();
        for target in [-max, max, -0., f64::from_bits(1)] {
            assert_eq!(control.advance(target).unwrap().to_bits(), target.to_bits());
        }
    }
    for ms in [0.01, 1., 60_000.] {
        let mut control = OnePole::new(48_000., ms, -max).unwrap();
        assert_eq!(control.advance(-max).unwrap().to_bits(), (-max).to_bits());
        let first = control.advance(max).unwrap();
        let expected = 1. - 2. * (-1000. / (48_000. * ms)).exp();
        assert!((first / max - expected).abs() < 5e-16);
        for _ in 0..1000 {
            let previous = control.value();
            let value = control.advance(max).unwrap();
            assert!((previous..=max).contains(&value));
        }
    }
}

#[test]
fn invalid_settings_and_values_leave_history_retryable() {
    let guard = HeapProbe::start();
    let mut control = OnePole::new(48_000., 20., 1.).unwrap();
    control.advance(0.5).unwrap();
    let mut reference = control.clone();
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            OnePole::new(bad, 1., 0.).unwrap_err(),
            SmoothError::SampleRate
        );
        assert_eq!(
            OnePole::new(1000., bad, 0.).unwrap_err(),
            SmoothError::TimeConstant
        );
        assert_eq!(
            OnePole::new(1000., 1., bad).unwrap_err(),
            SmoothError::NonFiniteValue
        );
        assert_eq!(control.reset(bad), Err(SmoothError::NonFiniteValue));
        assert_eq!(control.advance(bad), Err(SmoothError::NonFiniteValue));
        assert_eq!(control.advance(0.75), reference.advance(0.75));
    }
    for rate in [1000_f64.next_down(), 768_000_f64.next_up()] {
        assert_eq!(
            OnePole::new(rate, 1., 0.).unwrap_err(),
            SmoothError::SampleRate
        );
    }
    for ms in [-f64::from_bits(1), 60_000_f64.next_up()] {
        assert_eq!(
            OnePole::new(1000., ms, 0.).unwrap_err(),
            SmoothError::TimeConstant
        );
    }
    guard.assert_empty();
}

#[test]
fn compressor_attack_and_release_use_the_same_time_convention() {
    let mut compressor = Compressor::new(48_000., -12., 2., 10., 20.).unwrap();
    let mut attack = OnePole::new(48_000., 10., 0.).unwrap();
    for _ in 0..480 {
        let _ = compressor.next_gain(1.);
        assert!((compressor.gain_reduction_db() - attack.advance(6.).unwrap()).abs() < 1e-13);
    }
    let mut release = OnePole::new(48_000., 20., attack.value()).unwrap();
    for _ in 0..960 {
        let _ = compressor.next_gain(0.);
        assert!((compressor.gain_reduction_db() - release.advance(0.).unwrap()).abs() < 1e-13);
    }
}

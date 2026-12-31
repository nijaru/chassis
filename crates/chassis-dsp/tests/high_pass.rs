//! Step, steady-state and finite-capture checks for the one-pole high-pass.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    eq::{EqError, HighPass},
    response::from_impulse,
};
use heap::HeapProbe;
use std::f64::consts::{PI, TAU};

#[test]
fn step_matches_geometric_decay_on_both_sides_of_quarter_rate() {
    for cutoff in [1e-8, 20. / 48_000., 0.125, 0.25, 0.375, 0.499] {
        let mut filter = HighPass::new(cutoff).unwrap();
        let (s, c) = (PI * cutoff).sin_cos();
        let initial = c / (c + s);
        let pole = (c - s) / (c + s);
        for n in 0..8192 {
            let expected = initial * pole.powi(n);
            let actual = filter.process_sample(1.);
            assert!((actual - expected).abs() < 2e-12, "cutoff={cutoff} n={n}");
        }
    }
}

#[test]
fn biased_tones_follow_prewarped_analog_gain_and_phase() {
    // Reuse one coherent period to avoid accumulating generator phase error.
    const N: usize = 4096;
    let mut tone = vec![0.; N];
    let mut block = vec![0.; N];
    for cutoff_bin in [1, 16, 512, 1024, 1900, 2047] {
        let cutoff = f64::from(cutoff_bin) / 4096.;
        let mut filter = HighPass::new(cutoff).unwrap();
        for bin in [0, 1, 27, cutoff_bin, 1003, 2047, 2048] {
            let f = f64::from(bin) / 4096.;
            for (i, x) in (0_i32..).zip(&mut tone) {
                *x = 0.25 + (TAU * f64::from(i * bin % 4096) / 4096.).cos();
            }
            filter.reset();
            for _ in 0..7 {
                block.copy_from_slice(&tone);
                filter.process(&mut block);
            }
            // H(jw) = jw/(1 + jw) with normalized, prewarped frequency w.
            let w = (PI * f).tan() / (PI * cutoff).tan();
            let (re, im) = if bin == 2048 {
                (1., 0.)
            } else {
                (w * w / (1. + w * w), w / (1. + w * w))
            };
            for (i, &actual) in (0_i32..).zip(&block) {
                let (sin, cos) = (TAU * f64::from(i * bin % 4096) / 4096.).sin_cos();
                let expected = re * cos - im * sin;
                assert!(
                    (actual - expected).abs() < 2e-12,
                    "cutoff bin={cutoff_bin} bin={bin} i={i} actual={actual} expected={expected}"
                );
            }
        }
    }
}

#[test]
fn low_cutoff_needs_a_long_capture_to_measure_dc_and_half_power() {
    let cutoff = 5. / 48_000.;
    let mut filter = HighPass::new(cutoff).unwrap();
    let mut impulse = vec![0.; 65536];
    impulse[0] = 1.;
    filter.process(&mut impulse);
    assert!(from_impulse(&impulse[..128], 0.).unwrap().0 > 0.9);
    assert!(from_impulse(&impulse, 0.).unwrap().0.abs() < 1e-12);
    let (re, im) = from_impulse(&impulse, cutoff).unwrap();
    assert!((re - 0.5).hypot(im - 0.5) < 1e-12);
    let (re, im) = from_impulse(&impulse, 0.5).unwrap();
    assert!((re - 1.).hypot(im) < 1e-12);
}

#[test]
fn blocks_clones_and_reset_match_scalar_history_without_heap_traffic() {
    let mut input = [0.; 257];
    for (i, x) in (0..).zip(&mut input) {
        *x = f64::from(i * 37 % 59 - 20) / 40.;
    }
    let guard = HeapProbe::start();
    let mut filter = HighPass::new(0.01).unwrap();
    let expected = input.map(|x| filter.process_sample(x).to_bits());
    for split in 0..=input.len() {
        filter.reset();
        let mut actual = input;
        filter.process(&mut actual[..split]);
        let mut copy = filter.clone();
        copy.process(&mut []);
        for block in actual[split..].chunks_mut(11) {
            copy.process(block);
        }
        assert_eq!(actual.map(f64::to_bits), expected);
    }
    guard.assert_empty();
}

#[test]
fn reject_unstable_settings_and_recover_from_invalid_audio_by_reset() {
    let guard = HeapProbe::start();
    for cutoff in [
        f64::NAN,
        f64::NEG_INFINITY,
        -1.,
        0.,
        f64::from_bits(1),
        0.5,
        1.,
        f64::INFINITY,
    ] {
        assert_eq!(HighPass::new(cutoff).unwrap_err(), EqError::Cutoff);
    }
    for cutoff in [1e-16, 0.5_f64.next_down()] {
        let mut filter = HighPass::new(cutoff).unwrap();
        let initial = filter.process_sample(1.);
        assert!(initial > 0.);
        assert!(filter.process_sample(1.).abs() < initial);
        assert!(filter.process_sample(f64::NAN).is_nan());
        filter.reset();
        assert_eq!(filter.process_sample(1.).to_bits(), initial.to_bits());
    }
    guard.assert_empty();
}

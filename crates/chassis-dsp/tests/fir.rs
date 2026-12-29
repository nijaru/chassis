//! Streaming FIR checked against full linear convolution and analytical responses.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    fir::{Fir, FirError},
    response::from_impulse,
};
use core::f64::consts::TAU;
use heap::HeapProbe;

// Scatter each input forward into the full output, including the tail.
fn convolve(input: &[f64], coefficients: &[f64]) -> Vec<f64> {
    let mut output = vec![0.; input.len() + coefficients.len() - 1];
    for (i, &sample) in input.iter().enumerate() {
        for (k, &weight) in coefficients.iter().enumerate() {
            output[i + k] += sample * weight;
        }
    }
    output
}

#[test]
fn irregular_blocks_and_drain_match_linear_convolution() {
    let input: Vec<_> = (0..97).map(|i| f64::from(i * 37 % 41 - 20) / 32.).collect();
    for len in [1, 2, 3, 6, 17, 64, 111] {
        // Small dyadic values make every product and sum exact in either order.
        let taps: Vec<_> = (0..len)
            .map(|k| f64::from(k * 13 % 23 - 11) / 16.)
            .collect();
        let expected = convolve(&input, &taps);
        let mut filter = Fir::new(taps.as_slice()).unwrap();
        assert_eq!(filter.drain_samples(), taps.len() - 1);
        for size in 1..=expected.len() {
            let mut actual = vec![0.; expected.len()];
            actual[..input.len()].copy_from_slice(&input);
            let guard = HeapProbe::start();
            filter.reset();
            for block in actual.chunks_mut(size) {
                filter.process(&mut []);
                filter.process(block);
            }
            assert_eq!(actual, expected);
            assert_eq!(filter.process_sample(0.).to_bits(), 0);
            guard.assert_empty();
        }
    }
}

#[test]
fn measured_impulse_and_complex_response_keep_leading_delay() {
    let taps = vec![0., 0., 1., 0., 0., 0.5];
    let original = taps.as_ptr();
    let mut filter: Fir<'static> = Fir::new(taps).unwrap();
    assert_eq!(filter.coefficients().as_ptr(), original);
    let mut impulse = [0.; 6];
    impulse[0] = 1.;
    let guard = HeapProbe::start();
    filter.process(&mut impulse);
    assert_eq!(&impulse[..], filter.coefficients());
    for f in [0., 0.013, 0.125, 0.25, 0.437, 0.5] {
        let measured = from_impulse(&impulse, f).unwrap();
        assert_eq!(Some(measured), from_impulse(filter.coefficients(), f));
        let (s1, c1) = (-TAU * f * 2.).sin_cos();
        let (s2, c2) = (-TAU * f * 5.).sin_cos();
        assert!((measured.0 - (c1 + 0.5 * c2)).hypot(measured.1 - (s1 + 0.5 * s2)) < 1e-14);
    }
    guard.assert_empty();
}

#[test]
fn shared_coefficients_keep_independent_histories_and_clone_state() {
    let taps = [0.25, -0.5, 0.125, 1.];
    let mut left = Fir::new(&taps).unwrap();
    let mut right = Fir::new(&taps).unwrap();
    assert_eq!(left.coefficients().as_ptr(), taps.as_ptr());
    left.process(&mut [0., 0., 0., 1., 2.]);
    let mut saved = left.clone();
    let guard = HeapProbe::start();
    assert_eq!(right.process_sample(0.).to_bits(), 0);
    left.reset();
    let mut silent = [0.; 3];
    left.process(&mut silent);
    assert_eq!(silent.map(f64::to_bits), [0; 3]);
    let mut tail = [0.; 3];
    saved.process(&mut tail);
    assert_eq!(tail.map(f64::to_bits), [-0.875, 1.25, 2.].map(f64::to_bits));
    assert_eq!(
        saved.process_sample(1.).to_bits(),
        left.process_sample(1.).to_bits()
    );
    guard.assert_empty();
}

#[test]
fn compensation_recovers_a_small_term_between_opposite_products() {
    let mut filter = Fir::new(&[1e20, 1., -1e20]).unwrap();
    filter.process(&mut [1., 1.]);
    assert_eq!(filter.process_sample(1.).to_bits(), 1_f64.to_bits());
}

#[test]
fn setup_rejects_invalid_coefficients_but_allows_mute_and_single_tap() {
    assert_eq!(Fir::new(&[]).unwrap_err(), FirError::Empty);
    for invalid in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        assert_eq!(Fir::new(&[0., invalid]).unwrap_err(), FirError::NonFinite);
    }
    let guard = HeapProbe::start();
    let mut gain = Fir::new(&[-2.]).unwrap();
    let mut mute = Fir::new(&[0.]).unwrap();
    assert_eq!(gain.drain_samples(), 0);
    assert_eq!(gain.process_sample(0.75).to_bits(), (-1.5_f64).to_bits());
    assert_eq!(mute.process_sample(1.).to_bits(), 0);
    drop((gain, mute));
    guard.assert_empty();
}

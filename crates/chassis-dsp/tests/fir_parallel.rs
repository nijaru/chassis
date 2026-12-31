//! Compare fixed response mixes with two independently rendered paths.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    fir::{Fir, FirError, blackman_low_pass, mix_complementary, mix_parallel, sample_peak_gain},
    gain::Crossfade,
    response::from_impulse,
};
use heap::HeapProbe;

fn check_mix(first: &[f64], second: &[f64], gains: [f64; 2]) {
    let mut taps = vec![f64::NAN; first.len().max(second.len())];
    let guard = HeapProbe::start();
    mix_parallel(first, second, gains, &mut taps).unwrap();
    guard.assert_empty();
    let [a, b] = gains;
    let mut mixer = Fir::new(&taps).unwrap();
    let mut left = Fir::new(first).unwrap();
    let mut right = Fir::new(second).unwrap();
    assert_eq!(
        mixer.drain_samples(),
        left.drain_samples().max(right.drain_samples())
    );
    let mut input: Vec<_> = (0..137)
        .map(|n| f64::from(n * 37 % 53 - 26) / 26.)
        .collect();
    input.resize(input.len() + mixer.drain_samples(), 0.);
    let expected: Vec<_> = input
        .iter()
        .map(|&x| a * left.process_sample(x) + b * right.process_sample(x))
        .collect();
    for chunk in input.chunks_mut(13) {
        mixer.process(chunk);
    }
    for (actual, target) in input.into_iter().zip(expected) {
        assert!((actual - target).abs() < 2e-15);
    }
    for i in 0..=256 {
        let f = f64::from(i) / 512.;
        let (xr, xi) = from_impulse(first, f).unwrap();
        let (yr, yi) = from_impulse(second, f).unwrap();
        let (re, im) = from_impulse(&taps, f).unwrap();
        assert!((re - (a * xr + b * yr)).hypot(im - (a * xi + b * yi)) < 2e-15);
    }
}

#[test]
fn parallel_renders_through_longer_drain_and_complex_sums() {
    let mut low = [0.; 65];
    blackman_low_pass(0.125, &mut low).unwrap();
    let mut aligned = [0.; 33];
    aligned[32] = 1.;
    for gains in [
        [1., 0.],
        [0., 0.],
        [-0.35, 1.7],
        Crossfade::EqualPower.gains(0.37).unwrap(),
    ] {
        check_mix(&[1.], &low, gains);
        check_mix(&low, &aligned, gains);
        check_mix(&[0.5, -1., 0., 0.125], &[1., 0.25], gains);
    }
}

#[test]
fn aligned_complement_matches_specialized_band_mix() {
    let mut low = [0.125, 0.75, 0.125];
    let high = [-0.125, 0.25, -0.125];
    let gains = [-0.5, 1.25];
    let mut out = [0.; 3];
    mix_parallel(&low, &high, gains, &mut out).unwrap();
    mix_complementary(&mut low, gains).unwrap();
    assert_eq!(out.map(f64::to_bits), low.map(f64::to_bits));
}

#[test]
fn unequal_delays_cancel_at_dc_but_attain_full_sample_peak() {
    let mut out = [0.; 3];
    mix_parallel(&[0., 1.], &[0., 0., 1.], [1., -1.], &mut out).unwrap();
    assert_eq!(out.map(f64::to_bits), [0_f64, 1., -1.].map(f64::to_bits));
    assert_eq!(from_impulse(&out, 0.), Some((0., 0.)));
    let gain = sample_peak_gain(&out).unwrap();
    assert_eq!(gain.to_bits(), 2_f64.to_bits());
    let mut input = [-1., 1., 0.];
    Fir::new(&out).unwrap().process(&mut input);
    assert_eq!(input[2].to_bits(), gain.to_bits());
}

#[test]
fn cancellation_survives_rounded_and_overflowing_products() {
    let max = f64::MAX;
    let eps = f64::EPSILON;
    let guard = HeapProbe::start();
    let mut out = [0.];
    for (x, y, a, b, expected) in [
        (1. + eps, 1., 1. - eps, -1., -eps * eps),
        (0.1, 0.1, 0.3, -0.3, 0.),
        (max, max, max, -max, 0.),
        (2., 1., max, -max, max),
        (2., 2., max, -max.next_down(), 2. * (max - max.next_down())),
    ] {
        for (p, q, gains) in [(x, y, [a, b]), (y, x, [b, a])] {
            mix_parallel(&[p], &[q], gains, &mut out).unwrap();
            assert_eq!(out[0].to_bits(), expected.to_bits());
        }
    }
    guard.assert_empty();
}

#[test]
fn rejection_preserves_output_including_late_overflow() {
    use FirError::{Empty, MixLength, MixOverflow, NonFinite, NonFiniteGain};
    let original = [f64::NAN, -0.];
    let mut out = original;
    let guard = HeapProbe::start();
    let mut reject = |x: &[f64], y: &[f64], gains, error| {
        assert_eq!(mix_parallel(x, y, gains, &mut out), Err(error));
        assert_eq!(out.map(f64::to_bits), original.map(f64::to_bits));
    };
    reject(&[], &[1.; 2], [1.; 2], Empty);
    reject(&[1.; 2], &[], [1.; 2], Empty);
    reject(&[f64::NAN], &[1.; 2], [0., 1.], NonFinite);
    reject(&[1.; 2], &[f64::INFINITY], [1., 0.], NonFinite);
    reject(&[1.; 2], &[1.], [1., f64::NAN], NonFiniteGain);
    reject(&[1.], &[1.; 2], [f64::NEG_INFINITY, 1.], NonFiniteGain);
    reject(&[1.], &[1.], [1.; 2], MixLength);
    reject(&[1.; 3], &[1.], [1.; 2], MixLength);
    reject(&[1.], &[0., f64::MAX], [1., 2.], MixOverflow);
    reject(&[0., 1.], &[1., 1.], [f64::MAX; 2], MixOverflow);
    guard.assert_empty();
}

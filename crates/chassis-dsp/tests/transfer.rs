//! Paired coherent capture phase, level and admission checks.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::tone::{bin, transfer};
use heap::HeapProbe;
use std::f64::consts::TAU;

#[test]
fn relative_phase_ignores_start_phase_and_unrelated_bins() {
    for phase in [-1.3, 0., 2.9] {
        let mut input = [0.; 257];
        let mut output = [0.; 257];
        for (n, (x, y)) in (0_u32..).zip(input.iter_mut().zip(&mut output)) {
            let t = TAU * f64::from(n) / 257.;
            *x = 0.5 * (7. * t + phase).cos() + (8. * t).sin();
            *y = 1.5 * (7. * t + phase + 0.8).cos() - 3. + (14. * t).sin();
        }
        let probe = HeapProbe::start();
        let (re, im) = transfer(&input, &output, 7).unwrap();
        assert!((re - 3. * 0.8_f64.cos()).hypot(im - 3. * 0.8_f64.sin()) < 1e-14);
        probe.assert_empty();
    }
}

#[test]
fn delayed_inverted_signal_matches_every_bin_including_dc_and_nyquist() {
    let mut input = [0_f32; 64];
    let mut output = [0_f64; 64];
    input[13] = 0.125;
    output[30] = -0.25;
    let probe = HeapProbe::start();
    for k in 0..=32 {
        let (re, im) = transfer(&input, &output, k).unwrap();
        let angle = -TAU * f64::from((k * 17) % 64) / 64.;
        assert!((re + 2. * angle.cos()).hypot(im + 2. * angle.sin()) < 2e-15);
    }
    assert_eq!(transfer(&output, &input, 0), Some((-0.5, 0.)));
    assert_eq!(transfer(&output, &input, 32), Some((0.5, 0.)));
    probe.assert_empty();
}

#[test]
fn matched_levels_cancel_even_when_absolute_bin_peaks_do_not_fit() {
    let probe = HeapProbe::start();
    for a in [f64::from_bits(1), f64::MIN_POSITIVE, 1., f64::MAX] {
        let input = [a, a, -a, -a];
        let output = [-a, a, a, -a];
        assert_eq!(transfer(&input, &output, 1), Some((0., -1.)));
        assert_eq!(transfer(&input, &input, 1), Some((1., 0.)));
    }
    let max = f64::MAX;
    let large = [max, max, -max, -max];
    assert_eq!(bin(&large, 1), None);
    let tiny = [f64::from_bits(1), 0., 0., 0., 0.];
    assert_eq!(bin(&tiny, 1), Some((0., 0.)));
    assert_eq!(transfer(&tiny, &tiny, 1), Some((1., 0.)));
    probe.assert_empty();
}

#[test]
fn scale_ratio_can_overflow_or_underflow_before_the_bin_ratio() {
    let small = 5e-310;
    let input = [small, 0., -small, 0.];
    for signal in [0.001, 0.0625] {
        let output = [0.5, signal, 0.5, -signal];
        let (re, im) = transfer(&input, &output, 1).unwrap();
        assert!(re.abs() < f64::EPSILON);
        assert!((im / (signal / small) + 1.).abs() < 1e-14);
    }
    let reference = [1e10, 0.001, 1e10, -0.001];
    let output = [0., 1e-320, 0., -1e-320];
    let (re, _) = transfer(&reference, &output, 1).unwrap();
    assert!(re > 0.);
    assert!((re - 1e-320 / 0.001).abs() <= f64::from_bits(1));
}

#[test]
fn missing_reference_is_not_silent_output() {
    let probe = HeapProbe::start();
    let wave = [1., 0., -1., 0.];
    assert_eq!(transfer(&wave, &[0.; 4], 1), Some((0., 0.)));
    assert_eq!(transfer(&wave, &[1.; 4], 1), Some((0., 0.)));
    assert_eq!(transfer(&[0.; 4], &wave, 1), None);
    assert_eq!(transfer(&[1.; 4], &wave, 1), None);
    assert_eq!(transfer(&[1., 1., 1., 1. + f64::EPSILON], &wave, 1), None);
    assert_eq!(transfer(&wave[..0], &wave[..0], 0), None);
    assert_eq!(transfer(&wave, &wave[..3], 1), None);
    assert_eq!(transfer(&wave, &wave, u32::MAX), None);
    assert_eq!(transfer(&[f64::MIN_POSITIVE], &[f64::MAX], 0), None);
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let invalid = [0., 1., bad, -1.];
        assert_eq!(transfer(&invalid, &wave, 1), None);
        assert_eq!(transfer(&wave, &invalid, 1), None);
    }
    probe.assert_empty();
}

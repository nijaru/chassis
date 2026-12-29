//! Independent distortion, scaling and admission checks.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::tone::{CoherentTone, harmonics};
use heap::HeapProbe;
use std::f64::consts::TAU;

#[test]
fn polynomial_distortion_separates_fundamental_and_orders() {
    for phase in [0., 0.125, -0.37] {
        for (a, b) in [(0.2, 0.), (0., -0.4), (0.2, -0.4)] {
            let mut capture = [0.; 997];
            let probe = HeapProbe::start();
            CoherentTone::new(997, 31, 0.8, phase)
                .unwrap()
                .fill(213, &mut capture);
            for x in &mut capture {
                *x += a * x.powi(2) + b * x.powi(3);
            }
            // sin² = (1 − cos 2θ)/2, sin³ = (3 sin θ − sin 3θ)/4.
            let fundamental = 0.8 + 0.75 * b * 0.8_f64.powi(3);
            let second = 0.5 * a * 0.8_f64.powi(2);
            let third = 0.25 * b * 0.8_f64.powi(3);
            for highest in [2, 3, 16] {
                let measured = harmonics(&capture, 31, highest).unwrap();
                let expected = if highest == 2 {
                    second
                } else {
                    second.hypot(third)
                };
                assert!((measured.fundamental_peak - fundamental).abs() < 1e-14);
                assert!((measured.thd - expected / fundamental).abs() < 1e-14);
            }
            probe.assert_empty();
        }
    }
}

#[test]
fn dc_unrelated_bins_and_excluded_orders_do_not_count() {
    let mut capture = [0.; 256];
    for (n, x) in (0_u32..).zip(&mut capture) {
        let t = TAU * f64::from(n) / 256.;
        *x = 2. + 0.25 * (7. * t + 0.3).cos() + 0.9 * (8. * t).sin() + 0.5 * (28. * t - 0.2).sin();
    }
    let low = harmonics(&capture, 7, 3).unwrap();
    assert!((low.fundamental_peak - 0.25).abs() < 1e-14);
    assert!(low.thd < 1e-14);
    let high = harmonics(&capture, 7, 4).unwrap();
    assert!((high.thd - 2.).abs() < 1e-13);
}

#[test]
fn scale_and_precision_do_not_change_the_ratio() {
    // Six samples of a sine of peak 2/√3 plus one quarter of its square.
    let wave = [0_f32, 1.25, 1.25, 0., -0.75, -0.75];
    let expected = 2. / 3_f64.sqrt();
    let measured = harmonics(&wave, 1, 2).unwrap();
    assert!((measured.fundamental_peak - expected).abs() < 1e-14);
    assert!((measured.thd - expected / 8.).abs() < 1e-14);
    for scale in [f64::MIN_POSITIVE, 1e-200, 1., 1e200, f64::MAX / 2.] {
        let capture = wave.map(|x| f64::from(x) * scale);
        let result = harmonics(&capture, 1, 2).unwrap();
        assert!((result.fundamental_peak / scale - expected).abs() < 1e-14);
        assert!((result.thd - measured.thd).abs() < 1e-14);
    }
}

#[test]
fn clean_high_bin_and_weak_harmonic_in_a_long_capture() {
    let mut capture = vec![0.; 65_537];
    let probe = HeapProbe::start();
    CoherentTone::new(65_537, 16_383, 1., 0.21)
        .unwrap()
        .fill(0, &mut capture);
    let clean = harmonics(&capture, 16_383, 2).unwrap();
    assert!(clean.thd < 1e-14);
    for x in &mut capture {
        *x += 2e-10 * *x * *x;
    }
    let weak = harmonics(&capture, 16_383, 2).unwrap();
    assert!((weak.thd - 1e-10).abs() < 1e-15);
    probe.assert_empty();
}

#[test]
fn refuse_unobservable_bins_and_unreliable_denominators() {
    let probe = HeapProbe::start();
    let mut wave = [0.; 32];
    CoherentTone::new(32, 3, 1., 0.).unwrap().fill(0, &mut wave);
    for (cycles, highest) in [(0, 2), (3, 0), (3, 1), (4, 4), (3, 6), (u32::MAX, u32::MAX)] {
        assert_eq!(harmonics(&wave, cycles, highest), None);
    }
    assert_eq!(harmonics::<f64>(&[], 1, 2), None);
    assert_eq!(harmonics(&[0.; 32], 1, 2), None);
    assert_eq!(harmonics(&wave, 1, 3), None);
    assert_eq!(harmonics(&wave.map(|x| 1. + x * 1e-15), 3, 2), None);
    assert_eq!(
        harmonics(
            &[
                f64::MAX,
                f64::MAX,
                -f64::MAX,
                -f64::MAX,
                -f64::MAX,
                f64::MAX
            ],
            1,
            2
        ),
        None
    );
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        wave[31] = bad;
        assert_eq!(harmonics(&wave, 3, 2), None);
    }
    probe.assert_empty();
}

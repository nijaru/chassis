//! Independent distortion, scaling and admission checks.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::tone::{CoherentTone, bin, harmonics, thd_plus_noise};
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
    let (re, im) = bin(&capture, 7).unwrap();
    assert!((re.hypot(im) - 0.25).abs() < 1e-14);
    assert!((im.atan2(re) - 0.3).abs() < 1e-14);
    let (re, im) = bin(&capture, 8).unwrap();
    assert!(re.hypot(im + 0.9) < 1e-14);
    let (re, im) = bin(&capture, 28).unwrap();
    assert!((re + 0.5 * 0.2_f64.sin()).hypot(im + 0.5 * 0.2_f64.cos()) < 1e-14);
    let low = harmonics(&capture, 7, 3).unwrap();
    assert!((low.fundamental_peak - 0.25).abs() < 1e-14);
    assert!(low.thd < 1e-14);
    let residual = thd_plus_noise(&capture, 7).unwrap();
    assert!((residual - 0.9_f64.hypot(0.5) / 0.25).abs() < 1e-13);
    let high = harmonics(&capture, 7, 4).unwrap();
    assert!((high.thd - 2.).abs() < 1e-13);
}

#[test]
fn scale_and_precision_do_not_change_the_ratio() {
    // Six samples of a sine of peak 2/√3 plus one quarter of its square.
    let wave = [0_f32, 1.25, 1.25, 0., -0.75, -0.75];
    let expected = 2. / 3_f64.sqrt();
    let measured = harmonics(&wave, 1, 2).unwrap();
    assert!((thd_plus_noise(&wave, 1).unwrap() - expected / 8.).abs() < 1e-14);
    assert!((measured.fundamental_peak - expected).abs() < 1e-14);
    assert!((measured.thd - expected / 8.).abs() < 1e-14);
    for scale in [f64::MIN_POSITIVE, 1e-200, 1., 1e200, f64::MAX / 2.] {
        let capture = wave.map(|x| f64::from(x) * scale);
        let result = harmonics(&capture, 1, 2).unwrap();
        assert!((thd_plus_noise(&capture, 1).unwrap() - measured.thd).abs() < 1e-14);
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
fn bin_scaling_depends_on_whether_the_negative_frequency_is_distinct() {
    let probe = HeapProbe::start();
    assert_eq!(bin(&[-0.75_f32], 0), Some((-0.75, 0.)));
    assert_eq!(bin(&[-3., 1.], 0), Some((-1., 0.)));
    assert_eq!(bin(&[-3., 1.], 1), Some((-2., 0.)));
    assert_eq!(bin(&[0., 1., 0., -1.], 1), Some((0., -1.)));
    for n in 3..=33_u32 {
        let mut capture = [0_f32; 33];
        capture[1] = 1.;
        for k in 0..=n / 2 {
            let (re, im) = bin(&capture[..n as usize], k).unwrap();
            // A unit impulse delayed one sample has unit raw magnitude.
            let angle = -TAU * f64::from(k) / f64::from(n);
            let gain = if k == 0 || k * 2 == n { 1. } else { 2. } / f64::from(n);
            assert!((re - gain * angle.cos()).hypot(im - gain * angle.sin()) < 1e-15);
        }
    }
    probe.assert_empty();
}

#[test]
fn weak_adjacent_bin_retains_phase_without_a_fundamental_gate() {
    let mut capture = vec![0.; 65_537];
    for (n, x) in (0_u32..).zip(&mut capture) {
        // Independent synthesis, with integer residues to avoid large angles.
        let angle = |k: u32| TAU * f64::from(n * k % 65_537) / 65_537.;
        *x = angle(12_345).cos() + 1e-10 * (angle(12_346) - 0.7).cos();
    }
    let probe = HeapProbe::start();
    let (re, im) = bin(&capture, 12_346).unwrap();
    assert!((re - 1e-10 * 0.7_f64.cos()).hypot(im + 1e-10 * 0.7_f64.sin()) < 1e-15);
    let a = 1e-17;
    assert_eq!(bin(&[1., a, 1., -a], 1), Some((0., -a)));
    probe.assert_empty();
}

#[test]
fn bins_handle_silence_extreme_scale_and_unrepresentable_results() {
    let probe = HeapProbe::start();
    assert_eq!(bin::<f64>(&[], 0), None);
    assert_eq!(bin(&[0.; 5], 2), Some((0., 0.)));
    assert_eq!(bin(&[0.; 5], 3), None);
    assert_eq!(bin(&[1.; 4], u32::MAX), None);
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(bin(&[0., 1., bad, -1.], 1), None);
    }
    for a in [f64::from_bits(1), f64::MIN_POSITIVE, f64::MAX] {
        assert_eq!(bin(&[a; 7], 0), Some((a, 0.)));
        assert_eq!(bin(&[-a, a, -a, a], 2), Some((-a, 0.)));
        assert_eq!(bin(&[a, 0., -a, 0.], 1), Some((a, 0.)));
    }
    let a = f64::MAX;
    assert_eq!(bin(&[a, a, -a, -a], 1), None);
    // The second harmonic exceeds f64::MAX, but its relative level is finite.
    let capture = [0.5 * a, a, -a, -a, a, a, -a, -a];
    assert_eq!(bin(&capture, 2), None);
    let thd = harmonics(&capture, 1, 2).unwrap().thd;
    assert!((thd - 7_f64.hypot(8.)).abs() < 1e-14);
    probe.assert_empty();
}

#[test]
fn direct_residual_survives_equal_rounded_powers() {
    // The quarter-rate cosine is zero on odd samples. The four added samples
    // have zero mean and zero projection onto both fundamental quadratures.
    let a = 1e-12_f64;
    let wave = [1., a, -1., a, 1., -a, -1., -a];
    let probe = HeapProbe::start();
    let power = wave.iter().map(|x| x * x).sum::<f64>() / 8.;
    assert_eq!(power.to_bits(), 0.5_f64.to_bits());
    let ratio = thd_plus_noise(&wave, 2).unwrap();
    assert!((ratio / a - 1.).abs() < 1e-14);
    probe.assert_empty();
}

#[test]
fn full_band_includes_nyquist_but_excludes_dc_and_both_quadratures() {
    let mut capture = [0.; 256];
    let probe = HeapProbe::start();
    for phase in [0., 0.25, -0.173] {
        CoherentTone::new(256, 111, 0.5, phase)
            .unwrap()
            .fill(113, &mut capture);
        for x in &mut capture {
            *x += 0.8;
        }
        assert!(thd_plus_noise(&capture, 111).unwrap() < 1e-14);
        for (i, x) in capture.iter_mut().enumerate() {
            *x += if i % 2 == 0 { 0.125 } else { -0.125 };
        }
        // Nyquist RMS equals its peak; no second harmonic fits below it.
        let expected = 0.125 / (0.5 / 2_f64.sqrt());
        assert!((thd_plus_noise(&capture, 111).unwrap() - expected).abs() < 1e-14);
    }
    probe.assert_empty();
}

#[test]
fn odd_capture_mixes_weak_spur_and_harmonic_at_arbitrary_phase() {
    let mut capture = [0.; 997];
    for phase in [0.2, -0.15, 0.5] {
        for (n, x) in (0_u32..).zip(&mut capture) {
            let t = TAU * f64::from(n) / 997.;
            *x = 0.3 + (3. * t + phase).sin() + 3e-10 * (6. * t).sin() + 4e-10 * (7. * t).cos();
        }
        let measured = thd_plus_noise(&capture, 3).unwrap();
        assert!((measured - 5e-10).abs() < 1e-15);
    }
}

#[test]
fn residual_rejects_invalid_fundamentals_but_needs_no_higher_order() {
    assert_eq!(thd_plus_noise::<f64>(&[], 1), None);
    assert_eq!(thd_plus_noise(&[0.; 8], 1), None);
    assert_eq!(thd_plus_noise(&[1.; 8], 1), None);
    assert_eq!(thd_plus_noise(&[1., -1., 1., -1.], 1), None);
    assert_eq!(thd_plus_noise(&[1., 1. + f64::EPSILON, 1., 1.], 1), None);
    assert_eq!(
        thd_plus_noise(&[f64::MAX, 0., -f64::MAX, -f64::MAX, 0., f64::MAX], 1),
        None
    );
    for bad in [0, 2, 3, u32::MAX] {
        assert_eq!(thd_plus_noise(&[1., 0., -1., 0.], bad), None);
    }
    for bad in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        assert_eq!(thd_plus_noise(&[1., 0., -1., bad], 1), None);
    }
    assert!(thd_plus_noise(&[1., 0., -1.], 1).unwrap() < 1e-14);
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

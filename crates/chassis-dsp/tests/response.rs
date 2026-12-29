//! Finite impulse response, phase, truncation and heap checks.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    eq::PeakingEq,
    response::{from_impulse, group_delay},
};
use heap::HeapProbe;
use std::f64::consts::TAU;

#[test]
fn exact_axes_delay_and_cancellation() {
    let probe = HeapProbe::start();
    for f in [0., 0.123, 0.25, 0.5] {
        assert_eq!(from_impulse::<f64>(&[], f), Some((0., 0.)));
        assert_eq!(from_impulse(&[1_f32], f), Some((1., 0.)));
    }
    let delay = [0_f32, 2.];
    assert_eq!(from_impulse(&delay, 0.), Some((2., 0.)));
    assert_eq!(from_impulse(&delay, 0.25), Some((0., -2.)));
    assert_eq!(from_impulse(&delay, 0.5), Some((-2., 0.)));
    assert_eq!(from_impulse(&[1., 1.], 0.5), Some((0., 0.)));
    assert_eq!(from_impulse(&[1e20, 1., -1e20], 0.), Some((1., 0.)));
    let taps = [0., 1e20, 0., -1., 0., -1e20];
    assert_eq!(from_impulse(&taps, 0.25), Some((0., -1.)));
    probe.assert_empty();
}

#[test]
fn asymmetric_fir_matches_direct_sum_off_grid() {
    let taps = [0.25_f32, -1., 0.125, 0., -0.7, 0.9, 0.3];
    for k in 0..=257 {
        let f = f64::from(k) / 514.;
        let mut expected = (0., 0.);
        for (n, sample) in (0_u32..).zip(taps) {
            let (sin, cos) = (-TAU * f * f64::from(n)).sin_cos();
            expected.0 += f64::from(sample) * cos;
            expected.1 += f64::from(sample) * sin;
        }
        let (re, im) = from_impulse(&taps, f).unwrap();
        assert!((re - expected.0).hypot(im - expected.1) < 1e-14);
    }
}

#[test]
fn long_delay_preserves_phase_next_to_nyquist() {
    let delay = 1_000_001_u32;
    let mut taps = vec![0.; delay as usize + 1];
    taps[delay as usize] = 1.;
    let delta = 0.5 - 0.5_f64.next_down();
    let (sin, cos) = (TAU * delta * f64::from(delay)).sin_cos();
    let probe = HeapProbe::start();
    let (re, im) = from_impulse(&taps, 0.5 - delta).unwrap();
    assert!((re + cos).hypot(im + sin) < 1e-15);
    probe.assert_empty();
}

#[test]
fn finite_capture_does_not_invent_the_missing_tail() {
    let mut band = PeakingEq::new(48_000., 1_200., 4., 12.).unwrap();
    let mut taps = vec![0.; 8192];
    taps[0] = 1.;
    band.process(&mut taps);
    let f = 1_200. / 48_000.;
    let (a, b) = band.response(f).unwrap();
    let error = |capture: &[f64]| {
        let (re, im) = from_impulse(capture, f).unwrap();
        (re - a).hypot(im - b)
    };
    let probe = HeapProbe::start();
    assert!(error(&taps[..16]) > 1.);
    assert!(error(&taps) < 1e-10);
    probe.assert_empty();
}

#[test]
fn pure_delay_survives_phase_wraps_and_extreme_scales() {
    let mut capture = vec![0.; 65_538];
    let probe = HeapProbe::start();
    for peak in [f64::from_bits(1), -1., f64::MAX] {
        capture[65_537] = peak;
        for f in [0., 0.12345, 0.25, 0.5_f64.next_down(), 0.5] {
            assert_eq!(group_delay(&capture, f), Some(65_537.));
        }
    }
    for peak in [f64::from_bits(1), f64::MAX] {
        assert_eq!(group_delay(&[peak, peak], 0.25), Some(0.5));
    }
    probe.assert_empty();
}

#[test]
fn symmetric_taps_retain_fractional_delay_except_at_nulls() {
    let probe = HeapProbe::start();
    for f in [0., 0.037, 0.25, 0.33, 0.428] {
        let delay = group_delay(&[0_f32, 1., 2., 2., 1.], f).unwrap();
        assert!((delay - 2.5).abs() < 1e-12);
    }
    for f in [1. / 3., 0.5] {
        assert_eq!(group_delay(&[1., 2., 2., 1.], f), None);
    }
    assert_eq!(group_delay(&[1., -1.], 0.), None);
    assert_eq!(group_delay(&[1., -1. + f64::EPSILON], 0.), None);
    // Equal and opposite taps plus a residual straddling the relative floor.
    for scale in [1e-250, 1., 1e250] {
        let residual = scale * f64::EPSILON;
        assert_eq!(group_delay(&[scale, -scale, 32. * residual], 0.), None);
        assert!(group_delay(&[scale, -scale, 33. * residual], 0.).is_some());
    }
    assert_eq!(
        group_delay(&[1., -1. + 2_f64.powi(-40)], 0.),
        Some(1. - 2_f64.powi(40))
    );
    probe.assert_empty();
}

#[test]
fn asymmetric_echo_matches_closed_form_including_negative_delay() {
    // H = 1 + a exp(-iωd). Differentiate its phase directly.
    let taps = [1., 0., 0., 0., 0., 0.5];
    for k in 0..=257 {
        let f = f64::from(k) / 514.;
        let cos = (TAU * f * 5.).cos();
        let expected = 5. * (0.25 + 0.5 * cos) / (1.25 + cos);
        assert!((group_delay(&taps, f).unwrap() - expected).abs() < 1e-13);
    }
    assert_eq!(group_delay(&taps, 0.5), Some(-5.));
}

#[test]
fn peaking_center_delay_converges_as_ringing_decays() {
    let f = 1_200. / 48_000.;
    for db in [-12., 12.] {
        let mut eq = PeakingEq::new(48_000., 1_200., 4., db).unwrap();
        let mut taps = vec![0.; 8192];
        taps[0] = 1.;
        eq.process(&mut taps);
        // Phase derivative of the prewarped analog prototype at its center.
        let a = 10_f64.powf(db / 40.);
        let expected = 8. * (a - a.recip()) / (TAU * f).sin();
        let probe = HeapProbe::start();
        assert!((group_delay(&taps[..16], f).unwrap() - expected).abs() > 1.);
        assert!((group_delay(&taps, f).unwrap() - expected).abs() < 1e-10);
        probe.assert_empty();
    }
}

#[test]
fn invalid_delay_inputs_and_silence_have_no_phase() {
    assert_eq!(group_delay::<f64>(&[], 0.), None);
    assert_eq!(group_delay(&[0., -0.], 0.25), None);
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(group_delay(&[1., bad], 0.), None);
        assert_eq!(group_delay(&[1.], bad), None);
    }
    for bad in [-f64::MIN_POSITIVE, 0.5_f64.next_up()] {
        assert_eq!(group_delay(&[1.], bad), None);
    }
}

#[test]
fn invalid_queries_samples_and_overflow_are_rejected() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(from_impulse(&[0., bad], 0.125), None);
        assert_eq!(from_impulse::<f32>(&[], bad), None);
    }
    for bad in [-f64::MIN_POSITIVE, 0.5_f64.next_up()] {
        assert_eq!(from_impulse(&[1.], bad), None);
    }
    assert_eq!(from_impulse(&[f64::MAX; 2], 0.), None);
}

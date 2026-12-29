//! Finite impulse response, phase, truncation and heap checks.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{eq::PeakingEq, response::from_impulse};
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

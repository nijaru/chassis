//! Independent interpolation, alignment and headroom references.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    delay::DelayLine,
    fir::{DesignError, Fir, lagrange_delay, sample_peak_gain},
    response::{from_impulse, group_delay},
};
use heap::HeapProbe;
use std::f64::consts::PI;

#[test]
fn endpoints_are_exact_and_invalid_fractions_are_rejected() {
    let guard = HeapProbe::start();
    for (u, index) in [(0., 1), (-0., 1), (1., 2)] {
        let mut expected = [0_f64; 4];
        expected[index] = 1.;
        assert_eq!(
            lagrange_delay(u).unwrap().map(f64::to_bits),
            expected.map(f64::to_bits)
        );
    }
    for u in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        -f64::from_bits(1),
        1_f64.next_up(),
    ] {
        assert_eq!(lagrange_delay(u), Err(DesignError::Fraction));
    }
    let tiny = 2_f64.powi(-60);
    assert!(lagrange_delay(tiny).unwrap()[2] > 0.);
    assert!(lagrange_delay(1_f64.next_down()).unwrap()[1] > 0.);
    guard.assert_empty();
}

#[test]
fn polynomial_moments_and_reversal_across_the_interval() {
    let guard = HeapProbe::start();
    for i in 0..=1024 {
        let u = f64::from(i) / 1024.;
        let h = lagrange_delay(u).unwrap();
        let mut reverse = lagrange_delay(1. - u).unwrap();
        reverse.reverse();
        assert_eq!(h.map(f64::to_bits), reverse.map(f64::to_bits));
        // For x[n] = n^degree at n=0, the delayed sample is (−1−u)^degree.
        for degree in 0..=3 {
            let actual: f64 = (0..4)
                .zip(h)
                .map(|(k, tap)| tap * f64::from(-k).powi(degree))
                .sum();
            assert!((actual - (-1. - u).powi(degree)).abs() < 4e-15);
        }
        assert!((group_delay(&h, 0.).unwrap() - (1. + u)).abs() < 1e-15);
        assert!((sample_peak_gain(&h).unwrap() - (1. + u * (1. - u))).abs() < 5e-16);
    }
    guard.assert_empty();
}

#[test]
fn half_sample_flattens_the_passband_without_removing_the_nyquist_null() {
    let taps = lagrange_delay(0.5).unwrap();
    let mut cubic = Fir::new(&taps).unwrap();
    let mut line = DelayLine::new(2).unwrap();
    let mut linear = [0.; 4];
    let mut impulse = [1., 0., 0., 0.];
    let guard = HeapProbe::start();
    for (&x, y) in impulse.iter().zip(&mut linear) {
        *y = line.tap_linear(x, 1, 0.5).unwrap();
        let _ = line.process_sample(x);
    }
    cubic.process(&mut impulse);
    for i in 0..=128 {
        let f = f64::from(i) / 256.;
        let (re, im) = from_impulse(&impulse, f).unwrap();
        let (lr, li) = from_impulse(&linear, f).unwrap();
        let c = (PI * f).cos();
        let magnitude = (3. * c - c.powi(3)) / 2.;
        let (sin, cos) = (-3. * PI * f).sin_cos();
        assert!((re - magnitude * cos).hypot(im - magnitude * sin) < 1e-15);
        assert!((lr.hypot(li) - c).abs() < 1e-15);
        if i == 128 {
            assert_eq!((re, im), (0., 0.));
            assert_eq!(group_delay(&impulse, f), None);
        } else {
            assert!((group_delay(&impulse, f).unwrap() - 1.5).abs() < 1e-12);
            if i > 0 {
                assert!(re.hypot(im) > lr.hypot(li));
            }
        }
    }
    guard.assert_empty();
}

#[test]
fn off_center_group_delay_changes_with_frequency() {
    // At u=1/4 the coefficients are [-7, 105, 35, -5]/128. At f=1/4
    // the response and its age-weighted sum are (-42-110i) and (-70-120i)
    // in the same units. Group delay is the real part of their quotient.
    let expected = (70. * 42. + 120. * 110.) / (42. * 42. + 110. * 110.);
    let h = lagrange_delay(0.25).unwrap();
    assert_eq!(group_delay(&h, 0.), Some(1.25));
    assert!((group_delay(&h, 0.25).unwrap() - expected).abs() < 1e-15);
    let reversed = lagrange_delay(0.75).unwrap();
    assert!((group_delay(&reversed, 0.25).unwrap() - (3. - expected)).abs() < 1e-15);
}

#[test]
fn bounded_step_pattern_attains_the_extra_sample_gain() {
    let taps = lagrange_delay(0.5).unwrap();
    let mut filter = Fir::new(&taps).unwrap();
    let guard = HeapProbe::start();
    let mut input = [-1., 1., 1., -1.];
    filter.process(&mut input);
    assert_eq!(input[3].to_bits(), 1.25_f64.to_bits());
    assert_eq!(
        sample_peak_gain(&taps).unwrap().to_bits(),
        input[3].to_bits()
    );
    guard.assert_empty();
}

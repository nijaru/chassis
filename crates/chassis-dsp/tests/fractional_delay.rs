//! Fractional tap order, finite history, phase and magnitude checks.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    delay::DelayLine,
    fir::Fir,
    response::{from_impulse, group_delay},
};
use heap::HeapProbe;
use std::f64::consts::PI;

#[test]
fn multiple_reads_match_independent_firs_through_wrap_and_drain() {
    let mut line = DelayLine::new(7).unwrap();
    let taps = [(0, 0.25), (1, 0.75), (3, 0.5), (6, 0.125), (6, 1.)];
    let mut filters = taps.map(|(age, fraction)| {
        let mut h = vec![0.; 8];
        h[age] = 1. - fraction;
        h[age + 1] = fraction;
        Fir::new(h).unwrap()
    });
    let mut source = [0.; 264];
    for (i, sample) in (0..).zip(&mut source[..257]) {
        *sample = f64::from(i * 37 % 53 - 26) / 32.;
    }
    let guard = HeapProbe::start();
    for block in [1, 2, 7, 11, 64, 264] {
        line.reset();
        for filter in &mut filters {
            filter.reset();
        }
        for chunk in source.chunks(block) {
            for &x in chunk {
                let oldest = line.tap(7).unwrap();
                for ((age, fraction), filter) in taps.into_iter().zip(&mut filters) {
                    let actual = line.tap_linear(x, age, fraction).unwrap();
                    let expected = filter.process_sample(x);
                    assert_eq!((actual + 0.).to_bits(), (expected + 0.).to_bits());
                }
                assert_eq!(line.process_sample(x).to_bits(), oldest.to_bits());
            }
        }
    }
    guard.assert_empty();
}

#[test]
fn priming_at_any_source_position_matches_explicit_indexing() {
    let mut line = DelayLine::new(5).unwrap();
    let source: Vec<_> = (0..61).map(|i| f64::from(i * 17 % 31 - 15) / 16.).collect();
    let guard = HeapProbe::start();
    for n in 0..=source.len() + 5 {
        line.prime_with_trailing_silence(
            &source[..n.min(source.len())],
            n.saturating_sub(source.len()),
        );
        let at = |age| {
            n.checked_sub(age)
                .and_then(|i| source.get(i))
                .copied()
                .unwrap_or(0.)
        };
        for age in 0..5 {
            for fraction in [0., 0.1, 0.5, 0.93, 1.] {
                let expected = (1. - fraction) * at(age) + fraction * at(age + 1);
                let actual = line.tap_linear(at(0), age, fraction).unwrap();
                assert!((actual - expected).abs() < 2e-16);
            }
        }
    }
    guard.assert_empty();
}

#[test]
fn endpoints_select_exact_bits_and_invalid_reads_leave_history_untouched() {
    let empty = DelayLine::new(0).unwrap();
    let mut line = DelayLine::new(3).unwrap();
    let samples = [f64::from_bits(0x7ff8_0000_0000_0042), -0., 1.];
    line.prime(&samples);
    let guard = HeapProbe::start();
    assert_eq!(
        empty.tap_linear(-0., 0, 0.).unwrap().to_bits(),
        (-0_f64).to_bits()
    );
    assert_eq!(empty.tap_linear(1., 0, f64::from_bits(1)), None);
    for (age, expected) in (1..).zip(samples.into_iter().rev()) {
        for (k, f) in [(age, 0.), (age - 1, 1.)] {
            assert_eq!(
                line.tap_linear(f64::NAN, k, f).unwrap().to_bits(),
                expected.to_bits()
            );
        }
    }
    for bad in [
        -f64::from_bits(1),
        1_f64.next_up(),
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
    ] {
        assert_eq!(line.tap_linear(2., 0, bad), None);
    }
    for (age, fraction) in [(3, f64::from_bits(1)), (4, 0.), (usize::MAX, 1.)] {
        assert_eq!(line.tap_linear(2., age, fraction), None);
    }
    for expected in samples {
        assert_eq!(line.process_sample(0.).to_bits(), expected.to_bits());
    }
    guard.assert_empty();
}

#[test]
fn finite_extremes_and_small_endpoint_weights() {
    let mut line = DelayLine::new(1).unwrap();
    for x in [f64::MAX, -f64::MAX, f64::from_bits(1)] {
        line.prime(&[x]);
        assert_eq!(line.tap_linear(x, 0, 0.5).unwrap().to_bits(), x.to_bits());
        assert_eq!(line.tap_linear(-x, 0, 0.5), Some(0.));
        for fraction in [0.25, 0.75] {
            assert!(line.tap_linear(-x, 0, fraction).unwrap().is_finite());
        }
    }
    line.prime(&[0.]);
    let f = 1_f64.next_down();
    assert_eq!(line.tap_linear(1., 0, f), Some(1. - f));
}

#[test]
fn half_sample_aligns_even_fir_phase_but_not_magnitude() {
    // Cubic binomial smoothing: H = exp(-i 3πf) cos³(πf).
    let mut wet = Fir::new(&[0.125, 0.375, 0.375, 0.125]).unwrap();
    let mut dry = DelayLine::new(2).unwrap();
    let mut a = [0.; 4];
    let mut b = [0.; 4];
    for (i, x) in [1., 0., 0., 0.].into_iter().enumerate() {
        a[i] = dry.tap_linear(x, 1, 0.5).unwrap();
        let _ = dry.process_sample(x);
        b[i] = wet.process_sample(x);
    }
    for i in 0..=64 {
        let f = f64::from(i) / 128.;
        let (ar, ai) = from_impulse(&a, f).unwrap();
        let (br, bi) = from_impulse(&b, f).unwrap();
        let c = (PI * f).cos();
        assert!((ar.hypot(ai) - c).abs() < 1e-15);
        assert!((br.hypot(bi) - c.powi(3)).abs() < 1e-15);
        if i == 64 {
            assert_eq!(group_delay(&a, f), None);
            assert_eq!(group_delay(&b, f), None);
        } else {
            assert!((group_delay(&a, f).unwrap() - 1.5).abs() < 1e-12);
            assert!((group_delay(&b, f).unwrap() - 1.5).abs() < 1e-10);
            assert!((ar * bi - ai * br).abs() < 1e-15);
            assert!(ar * br + ai * bi > 0.);
        }
    }
}

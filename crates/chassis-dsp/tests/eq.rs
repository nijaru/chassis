//! Independent response, state and heap checks for the public filter.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::eq::{EqError, PeakingEq};
use chassis_dsp::meter::difference;
use chassis_dsp::response::from_impulse;
use heap::HeapProbe;
use std::f64::consts::PI;

// Analog peaking prototype evaluated at the bilinear prewarped frequency.
// Returns the complex response, without using any digital coefficients.
fn reference(rate: f64, center: f64, q: f64, db: f64, hz: f64) -> (f64, f64) {
    let w = (PI * hz / rate).tan() / (PI * center / rate).tan();
    let a = 10_f64.powf(db / 40.0);
    let real = 1.0 - w * w;
    let numerator = w * a / q;
    let denominator = w / (q * a);
    let norm = real * real + denominator * denominator;
    (
        (real * real + numerator * denominator) / norm,
        real * (numerator - denominator) / norm,
    )
}

#[test]
fn measured_impulse_response_matches_prewarped_prototype() {
    for (rate, center, q, db) in [
        (44_100., 250., 0.7, 12.),
        (48_000., 1_200., 4., -18.),
        (96_000., 32_000., 2., 6.),
    ] {
        let mut impulse = vec![0.; 8192];
        impulse[0] = 1.;
        let mut band = PeakingEq::new(rate, center, q, db).unwrap();
        band.process(&mut impulse);
        for hz in [0., center * 0.5, center, center * 1.25, rate * 0.5] {
            let measured = from_impulse(&impulse, hz / rate).unwrap();
            let expected = reference(rate, center, q, db, hz);
            let (re, im) = band.response(hz / rate).unwrap();
            assert!((re - expected.0).hypot(im - expected.1) < 1e-10);
            assert!((re - measured.0).hypot(im - measured.1) < 1e-10);
            assert!(
                (measured.0 - expected.0).hypot(measured.1 - expected.1) < 1e-10,
                "{center} Hz, {db} dB at {hz} Hz: {measured:?} vs {expected:?}"
            );
        }
    }
}

#[test]
fn center_gain_and_inverse_responses() {
    for center in [1., 1_000., 25_000., 49_999.] {
        for q in [0.05, 1., 100.] {
            let boost = PeakingEq::new(100_000., center, q, 48.).unwrap();
            let cut = PeakingEq::new(100_000., center, q, -48.).unwrap();
            let cycles = center / 100_000.;
            // Coefficient rounding shifts narrow resonances near the endpoints.
            let tolerance = if (10.0..=49_990.).contains(&center) {
                1e-9
            } else {
                5e-4
            };
            for (band, db) in [(&boost, 48.), (&cut, -48.)] {
                let (re, im) = band.response(cycles).unwrap();
                let gain = 10_f64.powf(db / 20.);
                assert!((re - gain).hypot(im) < tolerance * gain);
            }
            for frequency in [cycles / 2., cycles, cycles.midpoint(0.5)] {
                let (a, b) = boost.response(frequency).unwrap();
                let (c, d) = cut.response(frequency).unwrap();
                assert!((a * c - b * d - 1.).hypot(a * d + b * c) < tolerance);
            }
        }
    }
}

#[test]
fn response_checks_domain_without_touching_history_or_heap() {
    for db in [0., 12.] {
        let mut band = PeakingEq::new(48_000., 500., 1., db).unwrap();
        let before = band.response(0.125);
        band.process(&mut [1., -0.25, 0.]);
        let mut uninterrupted = band.clone();
        let probe = HeapProbe::start();
        for bad in [
            -f64::EPSILON,
            0.5_f64.next_up(),
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert_eq!(band.response(bad), None);
        }
        for f in [0., 0.5] {
            assert_eq!(band.response(f), Some((1., 0.)));
        }
        if db == 0. {
            assert_eq!(before, Some((1., 0.)));
        }
        for sample in [0., 0.25, -0.5, 0.] {
            assert_eq!(band.response(0.125), before);
            assert_eq!(
                band.process_sample(sample).to_bits(),
                uninterrupted.process_sample(sample).to_bits()
            );
        }
        probe.assert_empty();
    }
}

#[test]
fn invalid_settings_are_not_clamped() {
    for bad in [f64::NAN, f64::NEG_INFINITY, f64::INFINITY] {
        assert_eq!(
            PeakingEq::new(bad, 1000., 1., 0.).unwrap_err(),
            EqError::SampleRate
        );
        assert_eq!(
            PeakingEq::new(48_000., 1000., 1., bad).unwrap_err(),
            EqError::Gain
        );
        assert_eq!(
            PeakingEq::new(48_000., 1000., bad, 0.).unwrap_err(),
            EqError::Q
        );
        assert_eq!(
            PeakingEq::new(48_000., bad, 1., 0.).unwrap_err(),
            EqError::Center
        );
    }
    for center in [-1., 0., 0.1, 23_999.9, 24_000., 25_000.] {
        assert_eq!(
            PeakingEq::new(48_000., center, 1., 0.).unwrap_err(),
            EqError::Center
        );
    }
    for q in [-1., 0., 0.049, 101.] {
        assert_eq!(
            PeakingEq::new(48_000., 1000., q, 0.).unwrap_err(),
            EqError::Q
        );
    }
    for db in [-49., 49.] {
        assert_eq!(
            PeakingEq::new(48_000., 1000., 1., db).unwrap_err(),
            EqError::Gain
        );
    }
    assert_eq!(
        PeakingEq::new(0., 1000., 1., 0.).unwrap_err(),
        EqError::SampleRate
    );
}

#[test]
fn supported_corners_keep_the_impulse_bounded() {
    let mut samples = vec![0.; 65_536];
    for center in [1., 25_000., 49_999.] {
        for q in [0.05, 100.] {
            for gain in [-48., 48.] {
                samples.fill(0.);
                samples[0] = 1.;
                PeakingEq::new(100_000., center, q, gain)
                    .unwrap()
                    .process(&mut samples);
                let ceiling = 10_f64.powf(48.0 / 20.0);
                assert!(samples.iter().all(|s| s.abs() <= ceiling));
            }
        }
    }
}

#[test]
fn bypass_preserves_bits_and_opposite_bands_cancel() {
    let mut samples = [-0., 0., 1., -0.75, 0.25, 0., 0., 0.];
    let original = samples;
    let band = |db| PeakingEq::new(48_000., 500., 1., db).unwrap();
    band(0.).process(&mut samples);
    assert_eq!(samples.map(f64::to_bits), original.map(f64::to_bits));
    band(12.).process(&mut samples);
    band(-12.).process(&mut samples);
    for (sample, expected) in samples.into_iter().zip(original) {
        assert!((sample - expected).abs() < 1e-13);
    }
}

#[test]
#[allow(clippy::float_cmp, reason = "reset must leave exact silence")]
fn channels_reset_and_partition_without_heap_activity() {
    let mut left = PeakingEq::new(48_000., 1000., 1., 6.).unwrap();
    let mut right = left.clone();
    let mut silence = [0.; 13];
    let mut input = [0.; 13];
    input[0] = 1.;
    input[10] = -0.5;
    let mut full = input;
    let mut split = input;
    let probe = HeapProbe::start();
    left.process(&mut full);
    right.process(&mut silence);
    left.reset();
    split[0] = left.process_sample(split[0]);
    left.process(&mut []);
    for block in split[1..].chunks_mut(5) {
        left.process(block);
    }
    let error = difference(&full, &split).unwrap();
    probe.assert_empty();
    assert_eq!(error.peak_index, None);
    assert_eq!((error.peak, error.rms), (0., 0.));
    assert_eq!(silence, [0.; 13]);
    assert_eq!(full.map(f64::to_bits), split.map(f64::to_bits));
}

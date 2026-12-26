//! Numerical checks of a mono estimate, not a meter certification suite.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::meter::{TruePeakMeter, estimated_true_peak, sample_peak};
use heap::HeapProbe;
use std::f64::consts::{PI, TAU};

fn tone(cycles: f64, degrees: f64, amplitude: f64) -> Vec<f64> {
    // 48 kHz, 10 ms raised-cosine tapers avoid abrupt start/end transients.
    (0..1920)
        .map(|n| {
            let edge = f64::from(n.min(1919 - n).min(480));
            let fade = 0.5 - 0.5 * (PI * edge / 480.0).cos();
            amplitude * fade * (TAU * cycles * f64::from(n) + degrees.to_radians()).sin()
        })
        .collect()
}

#[test]
fn quarter_rate_tone_exposes_the_sample_peak_miss() {
    let samples = tone(0.25, 45., 1.0);
    assert!((sample_peak(&samples) - 0.5_f64.sqrt()).abs() < 1e-12);
    assert!((estimated_true_peak(&samples) - 1.).abs() < 1e-4);
}

#[test]
fn tapered_tones_cover_phase_and_above_full_scale() {
    // Independently synthesized mono counterparts of EBU Tech 3341 tests 15–19.
    for (cycles, degrees, amplitude, target) in [
        (0.25, 0., 0.5, -6.),
        (0.25, 45., 0.5, -6.),
        (1. / 6., 60., 0.5, -6.),
        (0.125, 67.5, 0.5, -6.),
        (0.25, 45., 1.41, 3.),
    ] {
        let db = 20. * estimated_true_peak(&tone(cycles, degrees, amplitude)).log10();
        assert!(
            (-0.4..=0.2).contains(&(db - target)),
            "{cycles} at {degrees}: {db}"
        );
    }
}

#[test]
fn high_frequency_tones_stay_within_the_grid_budget() {
    // At 4/9 cycles/sample the 8× grid can miss a crest by ten degrees.
    for cycles in [4. / 9., 20_000. / 44_100.] {
        for phase in [0., 5., 10., 22.5, 45., 90.] {
            let db = 20. * estimated_true_peak(&tone(cycles, phase, 1.)).log10();
            assert!(db.abs() < 0.15, "{cycles} at {phase}: {db}");
        }
    }
}

// Reconstruct a short zero-extended input directly at 128× using ideal sinc,
// without the production window, phase table, streaming delay or padding loop.
fn reference(input: &[f64]) -> f64 {
    let end = i32::try_from(input.len()).unwrap() + 8;
    (-8 * 128..end * 128)
        .map(|n| {
            let t = f64::from(n) / 128.;
            input
                .iter()
                .zip(0..)
                .map(|(&x, k)| {
                    let angle = PI * (t - f64::from(k));
                    if angle == 0. {
                        x
                    } else {
                        x * angle.sin() / angle
                    }
                })
                .sum::<f64>()
                .abs()
        })
        .fold(0., f64::max)
}

#[test]
fn short_transients_match_dense_reconstruction() {
    for input in [
        &[1., 1.][..],
        &[-0.5, 1., 0.8, -0.1],
        &[0., -0.9, -1., 0.5, 0.4],
    ] {
        let error_db = 20. * (estimated_true_peak(input) / reference(input)).log10();
        assert!(error_db.abs() < 0.15, "{input:?}: {error_db}");
    }
}

#[test]
#[allow(clippy::float_cmp, reason = "exact sample peaks and reset sentinels")]
fn edges_latency_and_finalization_are_explicit() {
    let mut meter = TruePeakMeter::new();
    assert_eq!(meter.finish_and_reset(), 0.);
    assert_eq!(estimated_true_peak(&[-0.5]), 0.5);
    for index in [0, 99] {
        let mut impulse = [0.; 100];
        impulse[index] = -1.;
        meter.observe(&impulse);
        assert_eq!(meter.finish_and_reset(), 1.);
    }
    meter.observe(&[1., 1.]);
    meter.observe(&[0.; 30]);
    assert_eq!(meter.peak(), 1.);
    meter.observe_sample(0.);
    assert!(meter.peak() > 1.26);
    let padded = meter.finish_and_reset();
    meter.observe(&[1., 1.]);
    assert_eq!(meter.finish_and_reset().to_bits(), padded.to_bits());
    assert_eq!(meter.finish_and_reset(), 0.);
}

#[test]
#[allow(clippy::float_cmp, reason = "exact sample peaks and reset sentinels")]
fn partitioning_channels_and_reset_need_no_heap() {
    let samples = [0.1_f32, -0.2, 0.5, -0.25, 0., 1., 1.];
    let expected = estimated_true_peak(&samples);
    let mut left = TruePeakMeter::new();
    let mut right = TruePeakMeter::new();
    let probe = HeapProbe::start();
    left.observe(&[5., 5.]);
    left.reset();
    for chunk in samples.chunks(3) {
        left.observe(chunk);
        left.observe::<f32>(&[]);
        right.observe_sample(0.);
    }
    let actual = left.finish_and_reset();
    let silent = right.finish_and_reset();
    probe.assert_empty();
    assert_eq!(expected.to_bits(), actual.to_bits());
    assert_eq!(silent, 0.);
}

#[test]
#[allow(clippy::float_cmp, reason = "exact sample peaks and reset sentinels")]
fn invalid_samples_are_not_hidden() {
    let mut meter = TruePeakMeter::new();
    meter.observe(&[f64::NEG_INFINITY, 0.]);
    assert_eq!(meter.peak(), f64::INFINITY);
    meter.observe_sample(f64::NAN);
    assert!(meter.finish_and_reset().is_nan());
    assert_eq!(meter.peak(), 0.);
}

//! Public sample-peak contract checks.

#![allow(
    clippy::float_cmp,
    reason = "inputs use exact binary values or widened f32"
)]

use chassis_dsp::meter::{PeakMeter, sample_peak};

#[test]
fn batch_and_streaming_match_expected_values_across_partitions() {
    let samples = [0.0f64, 0.125, -0.5, 0.25, -1.0, 0.75, 0.375, -0.625, 0.0625];
    let expected = 1.0;

    assert_eq!(sample_peak(&samples), expected);
    for block_size in 1..=samples.len() {
        let mut meter = PeakMeter::new();
        for block in samples.chunks(block_size) {
            meter.observe(block);
        }
        assert_eq!(meter.peak(), expected, "block size {block_size}");
    }
}

#[test]
fn empty_and_reset_return_zero() {
    let empty: [f32; 0] = [];
    assert_eq!(sample_peak(&empty), 0.0);

    let mut meter = PeakMeter::new();
    meter.observe(&[-0.75f32]);
    assert_eq!(meter.peak(), 0.75);
    meter.reset();
    assert_eq!(meter.peak(), 0.0);

    meter.observe_sample(-0.0);
    assert_eq!(meter.peak(), 0.0);
}

#[test]
fn f32_samples_are_widened_without_rounding() {
    let samples = [0.1f32, -0.25];
    assert_eq!(sample_peak(&samples), 0.25);
    assert_eq!(sample_peak(&[samples[0]]), f64::from(0.1f32));

    let smallest = f32::from_bits(1);
    let mut meter = PeakMeter::new();
    meter.observe(&[smallest]);
    assert_eq!(meter.peak(), f64::from(smallest));
    assert_ne!(meter.peak(), 0.0);
}

#[test]
fn non_finite_inputs_are_observable() {
    let mut meter = PeakMeter::new();
    meter.observe(&[f64::NEG_INFINITY, 1.0]);
    assert_eq!(meter.peak(), f64::INFINITY);

    meter.reset();
    meter.observe(&[1.0, f64::NAN, 2.0]);
    assert!(meter.peak().is_nan());

    meter.reset();
    assert_eq!(meter.peak(), 0.0);
}

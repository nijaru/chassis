//! Public sample-peak and RMS contract checks.

#![allow(
    clippy::float_cmp,
    reason = "inputs use exact binary values or widened f32"
)]

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::meter::{
    Difference, DifferenceMeter, PeakMeter, RmsMeter, difference, rms, sample_peak,
};

#[test]
fn every_partition_preserves_first_peak_and_cumulative_rms() {
    let a = [0_f32, 1., -1., 0., 0., 0.5, -0.25, 0.];
    let b = [0.25, 1., 1., 1e-9, -2., 0.125, 0.25, 1.];
    let expected = difference(&a, &b).unwrap();
    assert_eq!(expected.peak_index, Some(2));
    let probe = heap::HeapProbe::start();
    let mut meter = DifferenceMeter::new();
    for mask in 0..128 {
        meter.reset();
        let mut start = 0;
        for end in 1..=a.len() {
            if end == a.len() || mask & (1 << (end - 1)) != 0 {
                let reading = meter.observe(&a[start..end], &b[start..end]).unwrap();
                assert_eq!(Some(reading), difference(&a[..end], &b[..end]));
                assert_eq!(meter.observe(&a[end..end], &b[end..end]), Some(reading));
                start = end;
            }
        }
        assert_eq!(meter.reading(), expected);
    }
    probe.assert_empty();
}

#[test]
fn invalid_blocks_leave_the_same_index_and_energy_for_retry() {
    let mut meter = DifferenceMeter::new();
    let probe = heap::HeapProbe::start();
    let before = meter.observe(&[1., 2.], &[1., 2.5]).unwrap();
    assert_eq!(meter.observe(&[0.], &[1., 2.]), None);
    for bad in [f64::NAN, f64::INFINITY, f64::MAX] {
        assert_eq!(meter.observe(&[0., -bad], &[10., bad]), None);
        assert_eq!(meter.reading(), before);
    }
    let retried = meter.observe(&[0_f32, 0.], &[0., 2.]);
    assert_eq!(retried, difference(&[1., 2., 0., 0.], &[1., 2.5, 0., 2.]));
    assert_eq!(meter.reading().peak_index, Some(3));
    meter.reset();
    assert_eq!(meter.reading(), DifferenceMeter::new().reading());
    probe.assert_empty();
}

#[test]
fn numerical_null_includes_empty_and_opposite_signed_zeros() {
    let null = Some(Difference {
        peak: 0.,
        rms: 0.,
        peak_index: None,
    });
    let probe = heap::HeapProbe::start();
    assert_eq!(difference::<f32, f64>(&[], &[]), null);
    assert_eq!(difference(&[-0_f32, 0.5, -1.], &[0., 0.5, -1.]), null);
    assert_eq!(difference(&[f64::MAX], &[f64::MAX]), null);
    probe.assert_empty();
}

#[test]
fn unadjusted_error_locates_the_first_largest_discrepancy() {
    let probe = heap::HeapProbe::start();
    let mut edited = [0_f32; 256];
    edited[255] = -0.5;
    let isolated = difference(&[0.; 256], &edited).unwrap();
    assert_eq!(isolated.peak_index, Some(255));
    assert_eq!(isolated.peak, 0.5);
    assert_eq!(isolated.rms, 0.5 / 16.);
    let reference = [0.25, 1., -1., 0.];
    for (gain, scale) in [(0.5, 0.5), (-1., 2.)] {
        let changed = reference.map(|x| gain * x);
        let error = difference(&reference, &changed).unwrap();
        assert_eq!(error.peak_index, Some(1));
        assert_eq!(error.peak, scale);
        assert!((error.rms - scale * (2.0625_f64 / 4.).sqrt()).abs() < 1e-15);
        assert_eq!(difference(&changed, &reference), Some(error));
    }
    probe.assert_empty();
}

#[test]
fn difference_widens_before_subtraction_and_preserves_extreme_peaks() {
    let probe = heap::HeapProbe::start();
    let wide = difference(&[f32::MAX], &[-f32::MAX]).unwrap();
    assert_eq!(wide.peak, 2. * f64::from(f32::MAX));
    assert_eq!(wide.rms, wide.peak);
    let tiny = difference(&[1_f32], &[1_f64.next_up()]).unwrap();
    assert_eq!(tiny.peak, f64::EPSILON);
    let smallest = f64::from_bits(1);
    let mut impulses = [0.; 16];
    impulses[5] = smallest;
    let sparse = difference(&[0.; 16], &impulses).unwrap();
    assert_eq!(sparse.peak, smallest);
    assert_eq!(sparse.peak_index, Some(5));
    assert_eq!(sparse.rms, 0.); // RMS underflows, but the peak still detects it.
    let huge = difference(&[0.; 4], &[0., f64::MAX, 0., 0.]).unwrap();
    assert_eq!(huge.rms, f64::MAX / 2.);
    probe.assert_empty();
}

#[test]
fn invalid_pairs_reject_the_entire_measurement() {
    let probe = heap::HeapProbe::start();
    assert_eq!(difference(&[0.], &[0., 0.]), None);
    assert_eq!(difference(&[f64::MAX], &[-f64::MAX]), None);
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(difference(&[0., bad], &[1., 0.]), None);
        assert_eq!(difference(&[1., 0.], &[0., bad]), None);
        assert_eq!(difference(&[bad], &[bad]), None);
    }
    probe.assert_empty();
}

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

#[test]
fn rms_matches_expected_values_across_partitions() {
    let samples = [0.5f64, -0.5, 0.25, -0.75, 0.125, 0.375];
    let expected = ((0.25 + 0.25 + 0.0625 + 0.5625 + 0.015_625 + 0.140_625) / 6.0f64).sqrt();

    let actual = rms(&samples);
    assert!((actual - expected).abs() <= 4.0 * f64::EPSILON);
    for block_size in 1..=samples.len() {
        let mut meter = RmsMeter::new();
        for block in samples.chunks(block_size) {
            meter.observe(block);
        }
        assert_eq!(meter.rms(), actual, "block size {block_size}");
    }
    assert!((rms(&[3.0f64, 4.0]) - 12.5f64.sqrt()).abs() <= f64::EPSILON);
    assert_eq!(rms(&[0.5f32, -0.5]), 0.5);
}

#[test]
fn rms_empty_reset_and_non_finite_policy() {
    let empty: [f64; 0] = [];
    assert_eq!(rms(&empty), 0.0);

    let mut meter = RmsMeter::new();
    meter.observe(&[1.0f64]);
    assert_eq!(meter.rms(), 1.0);
    meter.reset();
    assert_eq!(meter.rms(), 0.0);

    meter.observe(&[f64::NEG_INFINITY, 1.0]);
    assert_eq!(meter.rms(), f64::INFINITY);
    meter.observe(&[f64::NAN]);
    assert!(meter.rms().is_nan());
    meter.reset();
    meter.observe(&[f64::NAN, 2.0]);
    assert!(meter.rms().is_nan());
}

#[test]
fn rms_handles_finite_samples_across_the_f64_range() {
    for value in [f64::from_bits(1), f64::MIN_POSITIVE, 1.0e200, f64::MAX] {
        assert_eq!(rms(&[value]), value);
        let mut meter = RmsMeter::new();
        meter.observe_sample(value);
        assert_eq!(meter.rms(), value);
    }
    assert_eq!(rms(&[f64::MAX, -f64::MAX]), f64::MAX);
    assert_eq!(
        rms(&[f64::MIN_POSITIVE, -f64::MIN_POSITIVE]),
        f64::MIN_POSITIVE
    );
}

fn extremes<S: Copy + Into<f64>>(zero: S, tiny: S, maximum: S, infinity: S, nan: S) {
    let probe = heap::HeapProbe::start();
    let mut peak = PeakMeter::new();
    let mut energy = RmsMeter::new();
    for block in [&[zero, zero][..], &[], &[tiny], &[maximum]] {
        peak.observe(block);
        energy.observe(block);
    }
    // The tiny term is below rounding precision next to the maximum.
    assert_eq!(peak.peak(), maximum.into());
    assert_eq!(energy.rms(), maximum.into() / 2.0);
    for sample in [infinity, nan, zero] {
        peak.observe(&[sample]);
        energy.observe(&[sample]);
    }
    assert!(peak.peak().is_nan() && energy.rms().is_nan());
    peak.reset();
    energy.reset();
    assert_eq!((peak.peak(), energy.rms()), (0.0, 0.0));
    peak.observe(&[tiny; 3]);
    energy.observe(&[tiny; 3]);
    assert_eq!((peak.peak(), energy.rms()), (tiny.into(), tiny.into()));
    probe.assert_empty();
}

#[test]
fn extremes_reset_and_continuation_without_heap_traffic() {
    extremes(0f32, f32::from_bits(1), f32::MAX, f32::INFINITY, f32::NAN);
    extremes(0f64, f64::from_bits(1), f64::MAX, f64::INFINITY, f64::NAN);
}

#[test]
fn rms_preserves_small_contributions_after_large_samples() {
    let mut meter = RmsMeter::new();
    meter.observe_sample(1.0e8);
    meter.observe_sample(1.0);
    meter.observe_sample(1.0);
    let naive = ((1.0e16f64 + 2.0) / 3.0).sqrt();
    assert_eq!(meter.rms(), naive);
}

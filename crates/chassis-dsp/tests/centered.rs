//! Independent references for signed mean and population deviation.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    meter::{CenteredLevel, CenteredMeter, centered_level, rms},
    response::correlation,
    stereo::encode_mid_side_planar,
};
use heap::HeapProbe;

#[test]
fn constants_silence_and_population_normalization() {
    for value in [0., -0.1, 3.7, -f64::MAX, f64::from_bits(1)] {
        assert_eq!(
            centered_level(&[value; 3]).unwrap().mean.to_bits(),
            value.to_bits()
        );
        let samples = vec![value; 100_003];
        let level = centered_level(&samples).unwrap();
        assert_eq!(level.mean.to_bits(), value.to_bits());
        assert_eq!(level.centered_rms.to_bits(), 0);
    }
    assert_eq!(
        centered_level(&[-3_f32, -1.]),
        Some(CenteredLevel {
            mean: -2.,
            centered_rms: 1.
        })
    );
    assert_eq!(
        centered_level(&[-7.]),
        Some(CenteredLevel {
            mean: -7.,
            centered_rms: 0.
        })
    );
}

#[test]
fn adjacent_samples_retain_variation_even_when_the_mean_rounds_to_an_endpoint() {
    for base in [1., 2_f64.powi(900), 2_f64.powi(-900)] {
        let step = base.next_up() - base;
        for pair in [[base, base.next_up()], [base.next_up(), base]] {
            let mut meter = CenteredMeter::new();
            for _ in 0..4096 {
                meter.observe(&pair).unwrap();
            }
            let level = meter.reading().unwrap();
            assert_eq!(level.mean.to_bits(), base.to_bits());
            assert!((level.centered_rms / step - 0.5).abs() < 1e-15);
        }
    }
}

#[test]
fn integer_residual_reference_survives_a_large_bias_and_every_partition() {
    let offsets: Vec<i32> = (0..257).map(|i| i * 37 % 61 - 30).collect();
    let bias = 2_f64.powi(50);
    let samples: Vec<_> = offsets.iter().map(|&x| bias + f64::from(x)).collect();
    // Remove the exact integer bias before centering, in two passes.
    let mean = f64::from(offsets.iter().sum::<i32>()) / 257.;
    let variance = offsets
        .iter()
        .map(|&x| (f64::from(x) - mean).powi(2))
        .sum::<f64>()
        / 257.;
    let guard = HeapProbe::start();
    let expected = centered_level(&samples).unwrap();
    assert_eq!(expected.mean.to_bits(), (bias + mean).to_bits());
    assert!((expected.centered_rms - variance.sqrt()).abs() < 3e-14);
    for split in 0..=samples.len() {
        let mut meter = CenteredMeter::new();
        meter.observe(&samples[..split]).unwrap();
        let _ = meter.reading();
        meter.observe(&samples[split..]).unwrap();
        let got = meter.reading().unwrap();
        assert_eq!(got.mean.to_bits(), expected.mean.to_bits());
        assert_eq!(got.centered_rms.to_bits(), expected.centered_rms.to_bits());
    }
    guard.assert_empty();
}

#[test]
fn changing_scales_opposite_extremes_and_cancellation() {
    for v in [
        f64::from_bits(1),
        f64::MIN_POSITIVE,
        1e-200,
        1e200,
        f64::MAX,
    ] {
        let level = centered_level(&[v, -v, v, -v]).unwrap();
        assert_eq!(level.mean.to_bits(), 0);
        assert_eq!(level.centered_rms.to_bits(), v.to_bits());
    }
    let level = centered_level(&[1e200, 3., -1e200]).unwrap();
    assert_eq!(level.mean.to_bits(), 1_f64.to_bits());
    let mut meter = CenteredMeter::new();
    for sample in [0., f64::from_bits(1), f64::MAX, -f64::MAX] {
        meter.observe(&[sample]).unwrap();
    }
    let level = meter.reading().unwrap();
    assert!((level.centered_rms / f64::MAX - 0.5_f64.sqrt()).abs() < 1e-15);
}

#[test]
fn strongly_correlated_channels_can_have_no_varying_mono_signal() {
    let mut left = [1.125, 0.875, 1.125, 0.875];
    let mut right = [0.875, 1.125, 0.875, 1.125];
    assert!(correlation(&left, &right).unwrap() > 0.96);
    assert_eq!(
        centered_level(&left).unwrap().centered_rms.to_bits(),
        0.125_f64.to_bits()
    );
    encode_mid_side_planar(&mut left, &mut right).unwrap();
    assert_eq!(rms(&left).to_bits(), 1_f64.to_bits());
    assert_eq!(centered_level(&left).unwrap().centered_rms.to_bits(), 0);
    assert_eq!(
        centered_level(&right),
        Some(CenteredLevel {
            mean: 0.,
            centered_rms: 0.125
        })
    );
}

#[test]
fn failed_blocks_do_not_commit_a_prefix_or_a_scale_change() {
    let guard = HeapProbe::start();
    let mut meter = CenteredMeter::new();
    meter.observe::<f64>(&[]).unwrap();
    assert_eq!(meter.reading(), None);
    assert_eq!(centered_level::<f32>(&[]), None);
    meter.observe(&[2_f32, -1.]).unwrap();
    let before = meter.reading();
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(meter.observe(&[f64::MAX, bad]), None);
        assert_eq!(centered_level(&[bad]), None);
        assert_eq!(meter.reading(), before);
    }
    meter.observe(&[3., 4.]).unwrap();
    assert_eq!(meter.reading(), centered_level(&[2., -1., 3., 4.]));
    meter.reset();
    assert_eq!(meter.reading(), None);
    guard.assert_empty();
}

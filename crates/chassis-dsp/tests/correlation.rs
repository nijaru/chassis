//! Streaming zero-lag correlation against independent references.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::response::{CorrelationMeter, correlation};
use heap::HeapProbe;

fn reference(x: &[f64], y: &[f64]) -> Option<f64> {
    let (mut dot, mut ex, mut ey) = (0., 0., 0.);
    for (&a, &b) in x.iter().zip(y) {
        dot += a * b;
        ex += a * a;
        ey += b * b;
    }
    if ex == 0. || ey == 0. {
        None
    } else {
        Some((dot / (ex * ey).sqrt()).clamp(-1., 1.))
    }
}

#[test]
fn identical_inverted_and_orthogonal_streams() {
    let guard = HeapProbe::start();
    assert_eq!(correlation(&[1_f32, -2., 0.5], &[3., -6., 1.5]), Some(1.));
    assert_eq!(correlation(&[1., -2., 0.5], &[-3., 6., -1.5]), Some(-1.));
    assert_eq!(correlation(&[1., 0.], &[0., 1.]), Some(0.));
    assert_eq!(correlation(&[1., 0., 0.], &[0., 1., 0.]), Some(0.));
    assert!(
        (correlation(&[1., 2., 3.], &[1., -1., 1.]).unwrap() - 2. / 42_f64.sqrt()).abs() < 1e-15
    );
    assert_eq!(
        correlation(&[1., 2., 3.], &[1., -1., 1.])
            .unwrap()
            .to_bits(),
        reference(&[1., 2., 3.], &[1., -1., 1.]).unwrap().to_bits()
    );
    guard.assert_empty();
}

#[test]
fn dc_and_unequal_levels_are_preserved() {
    // No mean removal: a constant offset is signal, not bias.
    assert_eq!(correlation(&[1., 1.], &[2., 2.]), Some(1.));
    assert!(
        (correlation(&[1., 1., 1.], &[1., 1., 2.]).unwrap() - 4. / 18_f64.sqrt()).abs() < 1e-15
    );
    // One stream 300 dB quieter still measures direction exactly.
    assert_eq!(correlation(&[1e250, -1e250], &[1e-250, -1e-250]), Some(1.));
    assert_eq!(correlation(&[1e-250, -1e-250], &[1e250, -1e250]), Some(1.));
    assert_eq!(
        correlation(&[f64::MAX, -f64::MAX], &[-f64::MAX, f64::MAX]),
        Some(-1.)
    );
    let tiny = f64::from_bits(1);
    assert_eq!(correlation(&[tiny, -tiny], &[tiny, -tiny]), Some(1.));
}

#[test]
fn partitions_match_one_shot_bit_for_bit() {
    let x: Vec<f64> = (0..211)
        .map(|i| f64::from(i * 37 % 53 - 26) / 27.)
        .collect();
    let y: Vec<f64> = (0..211)
        .map(|i| f64::from(i * 11 % 41 - 20) / 19.)
        .collect();
    let expected = correlation(&x, &y).unwrap();
    let guard = HeapProbe::start();
    for block in [1_usize, 2, 3, 7, 64, 211] {
        let mut meter = CorrelationMeter::new();
        for chunk in x.chunks(block).zip(y.chunks(block)) {
            meter.observe(chunk.0, chunk.1).unwrap();
        }
        assert_eq!(meter.correlation().unwrap().to_bits(), expected.to_bits());
    }
    // A new peak late in the stream rescales earlier sums in the same order.
    let mut meter = CorrelationMeter::new();
    meter.observe(&[1.], &[1.]).unwrap();
    meter.observe(&[1e200], &[-1e200]).unwrap();
    assert_eq!(meter.correlation(), Some(-1.));
    assert_eq!(
        meter.correlation().unwrap().to_bits(),
        correlation(&[1., 1e200], &[1., -1e200]).unwrap().to_bits()
    );
    guard.assert_empty();
}

#[test]
fn empty_silence_and_invalid_blocks_are_rejected_without_state_change() {
    let guard = HeapProbe::start();
    assert_eq!(correlation::<f64, f64>(&[], &[]), None);
    assert_eq!(correlation(&[1., 2.], &[1.]), None);
    assert_eq!(correlation(&[0., 0.], &[1., 2.]), None);
    assert_eq!(correlation(&[1., 2.], &[0., 0.]), None);
    assert_eq!(correlation(&[1., f64::NAN], &[1., 2.]), None);
    assert_eq!(correlation(&[1., 2.], &[f64::INFINITY, 2.]), None);
    let mut meter = CorrelationMeter::new();
    assert_eq!(meter.correlation(), None);
    meter.observe(&[0_f64][..0], &[0_f64][..0]).unwrap();
    assert_eq!(meter.correlation(), None);
    meter.observe(&[1., 2.], &[2., 4.]).unwrap();
    let before = meter.correlation();
    assert_eq!(meter.observe(&[1.], &[1., 2.]), None);
    assert_eq!(meter.observe(&[f64::NAN], &[1.]), None);
    assert_eq!(meter.observe(&[1.], &[f64::NEG_INFINITY]), None);
    assert_eq!(meter.correlation(), before);
    // Retry after correcting the block.
    meter.observe(&[3.], &[6.]).unwrap();
    assert!((meter.correlation().unwrap() - 1.).abs() < 1e-15);
    meter.reset();
    assert_eq!(meter.correlation(), None);
    guard.assert_empty();
}

#[test]
fn sum_and_difference_energy_relate_through_correlation() {
    let x = [1., 2., -1., 0.5, -3.];
    let y = [0.5, -1., 2., 2., 1.];
    let r = correlation(&x, &y).unwrap();
    let energy = |v: &[f64]| v.iter().map(|s| s * s).sum::<f64>();
    // sum(x^2)+sum(y^2) = sum((x+y)^2) + sum((x-y)^2) - 2*sum(xy) identity:
    // E_sum + E_diff = 2*(E_x + E_y), and rho = sum(xy)/sqrt(E_x E_y).
    let sum: Vec<_> = x.iter().zip(y.iter()).map(|(&a, &b)| a + b).collect();
    let diff: Vec<_> = x.iter().zip(y.iter()).map(|(&a, &b)| a - b).collect();
    let (ex, ey) = (energy(&x), energy(&y));
    let dot = x.iter().zip(y.iter()).map(|(&a, &b)| a * b).sum::<f64>();
    assert!(((energy(&sum) + energy(&diff)) - 2. * (ex + ey)).abs() < 1e-14);
    assert!(((dot / (ex * ey).sqrt()) - r).abs() < 1e-15);
    assert!((energy(&sum) - (ex + ey + 2. * dot)).abs() < 1e-14);
}

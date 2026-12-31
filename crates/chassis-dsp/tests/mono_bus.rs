//! Mono contributions to existing planar stereo mixes.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    gain::Crossfade,
    smooth::LinearRamp,
    stereo::{BusLengthMismatch, add_mono, add_mono_per_frame},
};
use heap::HeapProbe;
use std::f64::consts::FRAC_PI_2;

#[test]
fn fixed_sends_accumulate_signed_sources_without_reweighting_the_bus() {
    let first = [1., -1., 0.5, -0.25];
    let second = [0.25, 0., 0.75, -1.];
    let mut left = [0.5; 4];
    let mut right = [-0.25; 4];
    let guard = HeapProbe::start();
    add_mono(&mut left, &mut right, &first, [1., 0.]).unwrap();
    add_mono(&mut left, &mut right, &second, [0., 1.]).unwrap();
    add_mono(&mut left, &mut right, &first, [-0.5, 1.25]).unwrap();
    for i in 0..4 {
        assert_eq!(left[i].to_bits(), (0.5 + 0.5 * first[i]).to_bits());
        assert_eq!(
            right[i].to_bits(),
            (second[i] + 1.25 * first[i] - 0.25).to_bits()
        );
    }
    guard.assert_empty();
}

#[test]
fn center_energy_and_reinforcement_depend_on_the_gain_law() {
    let guard = HeapProbe::start();
    for (law, power) in [(Crossfade::Linear, 0.5), (Crossfade::EqualPower, 1.)] {
        let mut left = [0.; 2];
        let mut right = [0.; 2];
        let source = [1., -1.];
        let pair = law.gains(0.5).unwrap();
        add_mono(&mut left, &mut right, &source, pair).unwrap();
        for (l, r) in left.into_iter().zip(right) {
            assert!((l * l + r * r - power).abs() < 1e-15);
        }
        add_mono_per_frame(&mut left, &mut right, &source, &[pair; 2]).unwrap();
        let peak = (2_f64 * power).sqrt();
        for channel in [left, right] {
            assert!((channel[0] - peak).abs() < 1e-15);
            assert!((channel[1] + peak).abs() < 1e-15);
        }
    }
    guard.assert_empty();
}

#[test]
fn moving_pan_matches_scalar_reference_at_every_split() {
    let mut source = [0.; 133];
    for (i, x) in (0..).zip(&mut source) {
        *x = f64::from(i * 37 % 53 - 26) / 26.;
    }
    let guard = HeapProbe::start();
    for law in [Crossfade::Linear, Crossfade::EqualPower] {
        let mut reference = [[0.; 2]; 133];
        for (i, (frame, x)) in (0..).zip(reference.iter_mut().zip(source)) {
            let p = f64::from(i.min(128)) / 128.;
            let (a, b) = match law {
                Crossfade::Linear => (1. - p, p),
                Crossfade::EqualPower => ((FRAC_PI_2 * p).cos(), (FRAC_PI_2 * p).sin()),
            };
            *frame = [0.25 + x * a, -0.5 + x * b];
        }
        for split in 0..=source.len() {
            let mut left = [0.25; 133];
            let mut right = [-0.5; 133];
            let mut scratch = [[0.; 2]; 133];
            let mut ramp = LinearRamp::new(0.).unwrap();
            ramp.set_target(1., 128).unwrap();
            for range in [0..split, split..source.len()] {
                let pairs = &mut scratch[..range.len()];
                for pair in &mut *pairs {
                    *pair = law.gains(ramp.value()).unwrap();
                    let _ = ramp.advance();
                }
                add_mono_per_frame(
                    &mut left[range.clone()],
                    &mut right[range.clone()],
                    &source[range],
                    pairs,
                )
                .unwrap();
            }
            for ((l, r), [x, y]) in left.into_iter().zip(right).zip(reference) {
                assert!((l - x).abs() < 5e-16 && (r - y).abs() < 5e-16);
            }
            assert_eq!(right[0].to_bits(), (-0.5_f64).to_bits());
            assert_eq!(left[128].to_bits(), 0.25_f64.to_bits());
        }
    }
    guard.assert_empty();
}

#[test]
fn every_length_combination_is_checked_before_writing_either_channel() {
    let original = [-0., 1., f64::NAN];
    let guard = HeapProbe::start();
    for l in 0..=3 {
        for r in 0..=3 {
            for n in 0..=3 {
                for pairs in [None, Some(0), Some(1), Some(2), Some(3)] {
                    let (mut left, mut right) = (original, original);
                    let x = &[1.; 3][..n];
                    let result = match pairs {
                        None => add_mono(&mut left[..l], &mut right[..r], x, [1.; 2]),
                        Some(k) => add_mono_per_frame(
                            &mut left[..l],
                            &mut right[..r],
                            x,
                            &[[1.; 2]; 3][..k],
                        ),
                    };
                    if l == n && r == n && pairs.unwrap_or(n) == n {
                        result.unwrap();
                    } else {
                        assert_eq!(
                            result,
                            Err(BusLengthMismatch {
                                left: l,
                                right: r,
                                source: n,
                                pairs
                            })
                        );
                        assert_eq!(left.map(f64::to_bits), original.map(f64::to_bits));
                        assert_eq!(right.map(f64::to_bits), original.map(f64::to_bits));
                    }
                }
            }
        }
    }
    guard.assert_empty();
}

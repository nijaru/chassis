//! Independent mono, energy and reconstruction checks for stereo transforms.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    meter::{rms, sample_peak},
    stereo::{
        LengthMismatch, decode_mid_side, decode_mid_side_planar, encode_mid_side,
        encode_mid_side_planar,
    },
};
use heap::HeapProbe;

#[test]
fn polarity_level_and_side_mute() {
    let guard = HeapProbe::start();
    for (input, expected) in [
        ([1., 1.], [1., 0.]),
        ([1., -1.], [0., 1.]),
        ([1., 0.], [0.5, 0.5]),
        ([0., 1.], [0.5, -0.5]),
        ([-0.75, 0.25], [-0.25, -0.5]),
    ] {
        let encoded = encode_mid_side(input);
        assert_eq!(encoded.map(f64::to_bits), expected.map(f64::to_bits));
        assert_eq!(
            decode_mid_side(encoded).map(f64::to_bits),
            input.map(f64::to_bits)
        );
        assert_eq!(
            decode_mid_side([encoded[0], 0.]).map(f64::to_bits),
            [expected[0].to_bits(); 2]
        );
        assert_eq!(
            decode_mid_side([encoded[0], -encoded[1]]).map(f64::to_bits),
            [input[1], input[0]].map(f64::to_bits)
        );
    }
    guard.assert_empty();
}

#[test]
fn mono_meter_readings_and_energy_match_integer_reference() {
    // All pairs of signed five-bit samples, normalized by 16.
    let mut left = [0.; 1024];
    let mut right = [0.; 1024];
    let mut peak = 0;
    let mut squares = 0;
    let mut energy = 0;
    for (i, (l, r)) in (0_i32..).zip(left.iter_mut().zip(&mut right)) {
        let (a, b) = (i / 32 - 16, i % 32 - 16);
        peak = peak.max((a + b).abs());
        squares += (a + b).pow(2);
        energy += a * a + b * b;
        *l = f64::from(a) / 16.;
        *r = f64::from(b) / 16.;
    }
    let guard = HeapProbe::start();
    encode_mid_side_planar(&mut left, &mut right).unwrap();
    assert_eq!(
        sample_peak(&left).to_bits(),
        (f64::from(peak) / 32.).to_bits()
    );
    assert!((rms(&left) - (f64::from(squares) / 1024.).sqrt() / 32.).abs() < 1e-15);
    let total: f64 = left.iter().chain(&right).map(|v| v * v).sum();
    assert_eq!((2. * total).to_bits(), (f64::from(energy) / 256.).to_bits());
    guard.assert_empty();
}

#[test]
fn every_split_matches_frames_and_round_trips_with_small_absolute_error() {
    let x: [_; 97] = std::array::from_fn(|i| (f64::from(u32::try_from(i).unwrap()) * 0.71).sin());
    let y = x.map(|v| v * v - 0.6);
    let guard = HeapProbe::start();
    for split in 0..=x.len() {
        let (mut a, mut b) = (x, y);
        for range in [0..split, split..x.len()] {
            encode_mid_side_planar(&mut a[range.clone()], &mut b[range]).unwrap();
        }
        for i in 0..x.len() {
            assert_eq!(
                [a[i], b[i]].map(f64::to_bits),
                encode_mid_side([x[i], y[i]]).map(f64::to_bits)
            );
        }
        for (mid, side) in a.chunks_mut(7).zip(b.chunks_mut(7)) {
            decode_mid_side_planar(mid, side).unwrap();
        }
        for i in 0..x.len() {
            assert!((a[i] - x[i]).abs() <= f64::EPSILON);
            assert!((b[i] - y[i]).abs() <= f64::EPSILON);
        }
    }
    guard.assert_empty();
}

#[test]
fn finite_midpoints_avoid_overflow_but_decode_is_not_a_limiter() {
    for v in [f64::MAX, f64::from_bits(1)] {
        assert_eq!(encode_mid_side([v, v])[0].to_bits(), v.to_bits());
        assert_eq!(encode_mid_side([v, -v])[1].to_bits(), v.to_bits());
    }
    assert!(decode_mid_side([f64::MAX; 2])[0].is_infinite());
    let recovered = decode_mid_side(encode_mid_side([1., 1e-30]));
    assert_eq!(recovered[1].to_bits(), 0_f64.to_bits());
}

#[test]
fn both_directions_reject_before_writing_and_allow_retry() {
    let guard = HeapProbe::start();
    for process in [encode_mid_side_planar, decode_mid_side_planar] {
        process(&mut [], &mut []).unwrap();
        for (first, second) in [(0, 2), (2, 1), (1, 2)] {
            let mut a = [1., -0.];
            let mut b = [-0.5, 0.25];
            let before = [a, b].map(|v| v.map(f64::to_bits));
            assert_eq!(
                process(&mut a[..first], &mut b[..second]),
                Err(LengthMismatch { first, second })
            );
            assert_eq!([a, b].map(|v| v.map(f64::to_bits)), before);
            process(&mut a, &mut b).unwrap();
        }
    }
    guard.assert_empty();
}

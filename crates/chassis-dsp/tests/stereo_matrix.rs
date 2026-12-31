//! Row order, simultaneous outputs, width and headroom of stereo matrices.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::stereo::{
    LengthMismatch, apply_matrix, apply_matrix_planar, decode_mid_side, encode_mid_side,
};
use heap::HeapProbe;

const ASYMMETRIC: [[f64; 2]; 2] = [[0.25, -1.5], [-0.75, -0.5]];

#[test]
fn rows_use_original_channels_in_left_right_order() {
    let guard = HeapProbe::start();
    for (rows, expected) in [
        ([[1., 0.], [0., 1.]], [0.75, -0.5]),
        ([[0., 1.], [1., 0.]], [-0.5, 0.75]),
        ([[-1., 0.], [0., 1.]], [-0.75, -0.5]),
        ([[0.5; 2]; 2], [0.125; 2]),
        (ASYMMETRIC, [0.9375, -0.3125]),
    ] {
        let actual = apply_matrix([0.75, -0.5], rows);
        assert_eq!(actual.map(f64::to_bits), expected.map(f64::to_bits));
    }
    guard.assert_empty();
}

#[test]
fn width_matches_independent_mid_side_processing() {
    let guard = HeapProbe::start();
    for width in [-1., 0., 0.5, 1., 1.5, 2.] {
        let same = 1_f64.midpoint(width);
        let opposite = 1_f64.midpoint(-width);
        let rows = [[same, opposite], [opposite, same]];
        for l in -16..16 {
            for r in -16..16 {
                let frame = [f64::from(l) / 16., f64::from(r) / 16.];
                let [mid, side] = encode_mid_side(frame);
                let expected = decode_mid_side([mid, width * side]);
                let actual = apply_matrix(frame, rows);
                // Dyadic inputs and weights are exact; ignore the sign of zero.
                for (x, y) in actual.into_iter().zip(expected) {
                    assert_eq!((x + 0.).to_bits(), (y + 0.).to_bits());
                }
            }
        }
    }
    guard.assert_empty();
}

#[test]
fn every_planar_split_matches_independent_integer_sums() {
    let mut left = [0.; 97];
    let mut right = [0.; 97];
    let mut expected = [[0.; 2]; 97];
    for (i, ((l, r), out)) in (0..).zip(left.iter_mut().zip(&mut right).zip(&mut expected)) {
        let x = i * 17 % 31 - 15;
        let y = i * 7 % 23 - 11;
        *l = f64::from(x) / 16.;
        *r = f64::from(y) / 16.;
        *out = [f64::from(x - 6 * y) / 64., f64::from(-3 * x - 2 * y) / 64.];
    }
    let guard = HeapProbe::start();
    for split in 0..=left.len() {
        let (mut l, mut r) = (left, right);
        for range in [0..split, split..left.len()] {
            apply_matrix_planar(&mut l[range.clone()], &mut r[range], ASYMMETRIC).unwrap();
        }
        for ((a, b), target) in l.into_iter().zip(r).zip(expected) {
            // Integer arithmetic has no negative zero.
            assert_eq!([a + 0., b + 0.].map(f64::to_bits), target.map(f64::to_bits));
        }
    }
    guard.assert_empty();
}

#[test]
fn row_bounds_are_attained_without_clipping() {
    let mut peaks = [0_f64; 2];
    for left in [-1., 1.] {
        for right in [-1., 1.] {
            for (peak, value) in peaks
                .iter_mut()
                .zip(apply_matrix([left, right], ASYMMETRIC))
            {
                *peak = peak.max(value.abs());
            }
        }
    }
    assert_eq!(peaks.map(f64::to_bits), [1.75_f64, 1.25].map(f64::to_bits));
}

#[test]
fn length_mismatch_is_transactional_in_both_directions() {
    let left = [f64::NAN, -0., 2.];
    let right = [1., -0., f64::INFINITY];
    let guard = HeapProbe::start();
    for (first, second) in [(0, 3), (3, 0), (2, 3), (3, 2)] {
        let (mut l, mut r) = (left, right);
        assert_eq!(
            apply_matrix_planar(&mut l[..first], &mut r[..second], ASYMMETRIC),
            Err(LengthMismatch { first, second })
        );
        assert_eq!(l.map(f64::to_bits), left.map(f64::to_bits));
        assert_eq!(r.map(f64::to_bits), right.map(f64::to_bits));
    }
    guard.assert_empty();
}

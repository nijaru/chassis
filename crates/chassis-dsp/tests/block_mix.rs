//! In-place audio mixing, distinct from fixed FIR coefficient design.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::gain::{MixLengthMismatch, mix, mix_per_frame};
use heap::HeapProbe;

#[test]
fn fixed_and_repeated_pairs_match_scalar_mixing_at_every_split() {
    let first: [f64; 67] = std::array::from_fn(|i| f64::from(i32::try_from(i).unwrap() - 33) / 32.);
    let mut second = first;
    second.rotate_left(17);
    let guard = HeapProbe::start();
    for [a, b] in [
        [1., 0.],
        [0., 1.],
        [0., 0.],
        [-1., 0.],
        [0.25, 0.75],
        [2., -1.5],
    ] {
        let expected: [f64; 67] = std::array::from_fn(|i| first[i] * a + second[i] * b);
        let mut fixed = first;
        mix(&mut fixed, &second, [a, b]).unwrap();
        assert_eq!(fixed.map(f64::to_bits), expected.map(f64::to_bits));
        let gains = [[a, b]; 67];
        for split in 0..=first.len() {
            let mut varying = first;
            for r in [0..split, split..first.len()] {
                mix_per_frame(&mut varying[r.clone()], &second[r.clone()], &gains[r]).unwrap();
            }
            assert_eq!(varying.map(f64::to_bits), fixed.map(f64::to_bits));
        }
    }
    guard.assert_empty();
}

#[test]
fn moving_gains_select_endpoints_invert_and_exceed_unity_without_clipping() {
    let mut samples = [f64::MAX, -0.5, 0.75, 1., 0.5];
    let other = [-0.5, f64::from_bits(1), 0.25, 1., 0.125];
    let pairs = [[1., 0.], [0., 1.], [-1., 1.], [1., 1.], [0.5, -2.]];
    let guard = HeapProbe::start();
    mix_per_frame(&mut samples, &other, &pairs).unwrap();
    let expected = [f64::MAX, f64::from_bits(1), -0.5, 2., 0.];
    assert_eq!(samples.map(f64::to_bits), expected.map(f64::to_bits));
    guard.assert_empty();
}

#[test]
fn length_checks_precede_all_writes() {
    use MixLengthMismatch::{Audio, Gains};
    let original = [f64::NAN, -0., 1.];
    let mut out = original;
    let guard = HeapProbe::start();
    mix(&mut [], &[], [1., 1.]).unwrap();
    mix_per_frame(&mut [], &[], &[]).unwrap();
    for n in [0, 2, 4] {
        let audio = &[1.; 4][..n];
        let pairs = &[[1., 1.]; 4][..n];
        let mismatch = Err(Audio {
            first: 3,
            second: n,
        });
        assert_eq!(mix(&mut out, audio, [1., 1.]), mismatch);
        assert_eq!(mix_per_frame(&mut out, audio, pairs), mismatch);
        assert_eq!(
            mix_per_frame(&mut out, &[1.; 3], pairs),
            Err(Gains {
                frames: 3,
                pairs: n
            })
        );
        assert_eq!(out.map(f64::to_bits), original.map(f64::to_bits));
    }
    guard.assert_empty();
}

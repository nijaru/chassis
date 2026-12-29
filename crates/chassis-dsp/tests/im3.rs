//! Two-tone product placement and independent amplitude references.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::tone::Im3Pair;
use heap::HeapProbe;
use std::f64::consts::TAU;

// Enumerate signed frequency combinations, not a list of folded harmonics.
// Each target must have only its intended source at the positive DFT index.
fn distinct(n: i64, a: i64, b: i64) -> bool {
    if !(0 < a && a < b && 2 * b < n) {
        return false;
    }
    for (p, q) in [(2, -1), (-1, 2)] {
        let target = p * a + q * b;
        if target <= 0 || 2 * target >= n {
            return false;
        }
        for i in -3_i64..=3 {
            for j in -3_i64..=3 {
                if i.abs() + j.abs() <= 3
                    && (i, j) != (p, q)
                    && (i * a + j * b).rem_euclid(n) == target
                {
                    return false;
                }
            }
        }
    }
    true
}

#[test]
fn every_small_pair_matches_signed_product_enumeration() {
    for frames in 0..=64_u32 {
        for a in 0..=frames / 2 + 1 {
            for b in 0..=frames / 2 + 1 {
                let pair = Im3Pair::new(frames, a, b);
                assert_eq!(
                    pair.is_some(),
                    distinct(frames.into(), a.into(), b.into()),
                    "{frames}: {a}, {b}"
                );
                if let Some(pair) = pair {
                    assert_eq!(pair.bins(), (2 * a - b, 2 * b - a));
                }
            }
        }
    }
}

#[test]
fn direct_and_folded_collisions_are_rejected_only_at_targets() {
    let probe = HeapProbe::start();
    // Difference line at 4; folded 2b at 26; folded a + 2b at 23.
    for (a, b) in [(8, 12), (12, 19), (9, 16)] {
        assert!(Im3Pair::new(64, a, b).is_none());
    }
    // Two cubic products coincide at bin 31, away from the requested lines.
    assert_eq!(Im3Pair::new(64, 9, 11).unwrap().bins(), (7, 13));
    assert!(Im3Pair::new(u32::MAX, u32::MAX - 1, u32::MAX).is_none());
    let pair = Im3Pair::new(u32::MAX, 1_800_000_000, 1_900_000_000).unwrap();
    assert_eq!(pair.bins(), (1_700_000_000, 2_000_000_000));
    probe.assert_empty();
}

#[test]
fn adjacent_products_match_asymmetric_cubic_expansion() {
    for (n, a, b) in [(257_u32, 17, 23), (480, 180, 190)] {
        let pair = Im3Pair::new(n, a, b).unwrap();
        let mut capture = vec![0.; n as usize];
        for (left, right, phase) in [(0.75, 0.25, 0.), (0.125, 0.5, -1.2), (0.4, 0.4, 0.37)] {
            for (i, sample) in (0_u32..).zip(&mut capture) {
                let angle = |k| TAU * f64::from((i * k) % n) / f64::from(n);
                *sample = left * (angle(a) + phase).sin() + right * (angle(b) - 0.3).cos();
            }
            let probe = HeapProbe::start();
            let (lo, hi) = pair.peaks(&capture).unwrap();
            assert!(lo < 1e-14 && hi < 1e-14);
            let cubic = -0.2_f64;
            for x in &mut capture {
                *x += 0.1 * x.powi(2) + cubic * x.powi(3);
            }
            // The mixed terms 3x²y and 3xy² each put one quarter of their
            // coefficient at the respective difference frequency.
            let common = 0.75 * cubic.abs() * left * right;
            let (lo, hi) = pair.peaks(&capture).unwrap();
            assert!((lo - common * left).abs() < 1e-14);
            assert!((hi - common * right).abs() < 1e-14);
            probe.assert_empty();
            #[allow(clippy::cast_possible_truncation, reason = "simulate f32 capture")]
            let single: Vec<_> = capture.iter().map(|&x| x as f32).collect();
            let (lo, hi) = pair.peaks(&single).unwrap();
            assert!((lo - common * left).abs() < 1e-8);
            assert!((hi - common * right).abs() < 1e-8);
        }
    }
}

#[test]
fn capture_must_match_the_plan_but_need_not_contain_carriers() {
    let pair = Im3Pair::new(64, 17, 18).unwrap();
    let probe = HeapProbe::start();
    assert_eq!(pair.peaks(&[0_f32; 64]), Some((0., 0.)));
    assert_eq!(pair.peaks(&[0.; 63]), None);
    assert_eq!(pair.peaks(&[0.; 65]), None);
    let mut wave = [0.; 64];
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        wave[63] = bad;
        assert_eq!(pair.peaks(&wave), None);
    }
    wave.as_chunks_mut::<4>().0.fill([0., 0.75, 0., -0.75]);
    let (lo, hi) = pair.peaks(&wave).unwrap();
    assert!((lo - 0.75).abs() < 1e-14 && hi < 1e-14);
    let m = f64::MAX;
    wave.as_chunks_mut::<4>().0.fill([m, m, -m, -m]);
    assert_eq!(pair.peaks(&wave), None);
    probe.assert_empty();
}

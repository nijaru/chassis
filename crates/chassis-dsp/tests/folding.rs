//! Single-tone harmonic placement and attribution limits.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::tone::{HarmonicBin, bin, harmonic_bin, harmonics};
use heap::HeapProbe;
use std::f64::consts::TAU;

#[test]
fn placements_match_direct_reflection_and_first_competing_order() {
    // Track the sampled frequency in half-bin units to reflect exactly at
    // Nyquist even for odd lengths. Enumerate every order without using a GCD.
    for frames in 3..=48_u32 {
        for cycles in 1..=(frames - 1) / 2 {
            let mut position = 0_i64;
            let mut step = 2 * i64::from(cycles);
            let mut bins = [0; 96];
            for slot in &mut bins {
                position += step;
                if position > i64::from(frames) {
                    position = 2 * i64::from(frames) - position;
                    step = -step;
                } else if position < 0 {
                    position = -position;
                    step = -step;
                }
                *slot = u32::try_from(position / 2).unwrap();
            }
            for highest in [1, 3, 17, 96] {
                for order in 1..=highest {
                    let target = bins[order as usize - 1];
                    let collision =
                        (1..=highest).find(|&i| i != order && bins[i as usize - 1] == target);
                    assert_eq!(
                        harmonic_bin(frames, cycles, order, highest),
                        Some(HarmonicBin {
                            bin: target,
                            aliased: 2 * order * cycles > frames,
                            collision,
                        }),
                        "N={frames}, k={cycles}, order={order}, limit={highest}"
                    );
                }
            }
        }
    }
}

#[test]
fn dc_and_nyquist_have_no_separate_mirror_order() {
    let probe = HeapProbe::start();
    let at = |order, highest| harmonic_bin(48, 8, order, highest).unwrap();
    assert_eq!(
        at(3, 8),
        HarmonicBin {
            bin: 24,
            aliased: false,
            collision: None
        }
    );
    assert_eq!(at(3, 9).collision, Some(9));
    assert_eq!(
        at(6, 11),
        HarmonicBin {
            bin: 0,
            aliased: true,
            collision: None
        }
    );
    assert_eq!(at(6, 12).collision, Some(12));
    assert_eq!(at(18, 18).collision, Some(6));
    probe.assert_empty();
}

#[test]
fn large_products_and_unrepresentable_next_orders_do_not_wrap() {
    let top = u32::MAX;
    let probe = HeapProbe::start();
    for args in [
        (0, 0, 1, 1),
        (1, 1, 1, 1),
        (10, 0, 1, 1),
        (10, 5, 1, 1),
        (11, 6, 1, 1),
        (10, top, 1, 1),
        (11, 5, 0, 1),
        (11, 5, 2, 1),
    ] {
        assert_eq!(harmonic_bin(args.0, args.1, args.2, args.3), None);
    }
    assert_eq!(
        harmonic_bin(top, top / 2, top, top),
        Some(HarmonicBin {
            bin: 0,
            aliased: true,
            collision: None,
        })
    );
    assert_eq!(
        harmonic_bin(top, top / 2, top - 1, top),
        Some(HarmonicBin {
            bin: top / 2,
            aliased: true,
            collision: Some(1),
        })
    );
    assert_eq!(
        harmonic_bin(top - 1, 1, top / 2, top).unwrap().collision,
        None
    );
    assert_eq!(harmonic_bin(7, 3, top, top).unwrap().collision, Some(3));
    probe.assert_empty();
}

#[test]
fn cubic_alias_can_be_separate_or_hidden_in_the_carrier() {
    let probe = HeapProbe::start();
    for cycles in [10, 12] {
        let mut capture = [0.; 48];
        for (n, x) in (0_u32..).zip(&mut capture) {
            *x = (TAU * f64::from((n * cycles) % 48) / 48.).cos().powi(3);
        }
        // cos³ θ = (3 cos θ + cos 3θ) / 4. At quarter rate both add in phase.
        let placement = harmonic_bin(48, cycles, 3, 3).unwrap();
        assert!(placement.aliased);
        let (re, im) = bin(&capture, placement.bin).unwrap();
        if cycles == 10 {
            assert_eq!(placement.bin, 18);
            assert_eq!(placement.collision, None);
            assert!((re - 0.25).hypot(im) < 1e-14);
        } else {
            assert_eq!(placement.bin, cycles);
            assert_eq!(placement.collision, Some(1));
            assert!((re - 1.).hypot(im) < 1e-14);
        }
        assert_eq!(harmonics(&capture, cycles, 3), None);
    }
    probe.assert_empty();
}

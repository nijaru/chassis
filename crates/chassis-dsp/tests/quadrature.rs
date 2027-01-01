//! Read-only quadrature from the stored phase, including sub-ulp offsets.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    phase::{Phase, Step},
    stereo::add_mono_per_frame,
};
use heap::HeapProbe;
use std::f64::consts::TAU;

#[test]
fn exact_axes_and_single_tick_neighbors_in_both_directions() {
    let tick = 2_f64.powi(-64);
    let guard = HeapProbe::start();
    for (turns, s, c) in [
        (0., 0., 1.),
        (0.25, 1., 0.),
        (0.5, 0., -1.),
        (0.75, -1., 0.),
    ] {
        let axis = Phase::new(turns).unwrap();
        assert_eq!(axis.sin_cos(), (s, c));
        for delta in [-tick, tick] {
            let mut phase = axis;
            phase.advance(Step::new(delta).unwrap());
            if turns != 0. {
                assert_eq!(phase.turns().to_bits(), turns.to_bits());
            }
            // First-order rotation: the second-order correction at one tick
            // is far below half an ulp of the unit component.
            let angle = TAU * delta;
            let (sin, cos) = phase.sin_cos();
            assert_eq!((sin, cos), (s + angle * c, c - angle * s));
            phase.advance(Step::new(-delta).unwrap());
            assert_eq!(phase, axis);
        }
    }
    guard.assert_empty();
}

#[test]
fn coherent_grid_matches_direct_angles_energy_and_rotation() {
    let guard = HeapProbe::start();
    let mut phase = Phase::new(0.).unwrap();
    let step = Step::new(37. / 4096.).unwrap();
    let quarter = Step::new(0.25).unwrap();
    for n in 0..4096 {
        let turns = f64::from((37 * n) % 4096) / 4096.;
        let angle = TAU * turns;
        let (s, c) = phase.sin_cos();
        assert!((s - angle.sin()).abs() < 1e-15);
        assert!((c - angle.cos()).abs() < 1e-15);
        assert!((s * s + c * c - 1.).abs() < 5e-16);
        let (rs, rc) = Phase::new(-turns).unwrap().sin_cos();
        assert!((rs + s).abs() < 3e-16 && (rc - c).abs() < 3e-16);
        let mut rotated = phase;
        rotated.advance(quarter);
        assert_eq!(rotated.sin_cos(), (c, -s));
        phase.advance(step);
    }
    assert_eq!(phase, Phase::new(0.).unwrap());
    guard.assert_empty();
}

#[test]
fn linked_modulation_survives_pauses_reversals_and_every_block_split() {
    const N: usize = 193;
    let guard = HeapProbe::start();
    let mut expected = [[0.; 2]; N];
    // Independent closed-form sample index, including a 32-frame hold.
    for (i, frame) in (0_i32..).zip(&mut expected) {
        let index = 7 + 3 * i.min(64) - 5 * (i - 96).max(0);
        let angle = TAU * f64::from(index.rem_euclid(128)) / 128.;
        *frame = [0.25 + 0.5 * angle.sin(), -0.25 + 0.5 * angle.cos()];
    }
    let steps = [3., 0., -5.].map(|x| Step::new(x / 128.).unwrap());
    for split in 0..=N {
        let mut phase = Phase::new(7. / 128.).unwrap();
        let mut left = [0.25; N];
        let mut right = [-0.25; N];
        let mut scratch = [[0.; 2]; N];
        for range in [0..split, split..N] {
            let pairs = &mut scratch[..range.len()];
            for (i, pair) in range.clone().zip(&mut *pairs) {
                let (s, c) = phase.sin_cos();
                *pair = [s, c];
                phase.advance(match i {
                    0..64 => steps[0],
                    64..96 => steps[1],
                    _ => steps[2],
                });
            }
            add_mono_per_frame(
                &mut left[range.clone()],
                &mut right[range.clone()],
                &[0.5; N][..range.len()],
                pairs,
            )
            .unwrap();
        }
        for ((l, r), [x, y]) in left.into_iter().zip(right).zip(expected) {
            assert!((l - x).abs() < 6e-16 && (r - y).abs() < 6e-16);
        }
    }
    guard.assert_empty();
}

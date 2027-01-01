//! Constant-slope modulation, tick precision and periodic stereo sweeps.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    gain::Crossfade,
    phase::{Phase, Step},
    stereo::add_mono_per_frame,
};
use heap::HeapProbe;

#[test]
fn one_tick_survives_zero_crossings_but_can_round_to_a_peak() {
    let tick = 2_f64.powi(-64);
    let guard = HeapProbe::start();
    for (turns, value, slope) in [
        (0., 0_f64, 4.),
        (0.25, 1., 0.),
        (0.5, 0., -4.),
        (0.75, -1., 0.),
    ] {
        let axis = Phase::new(turns).unwrap();
        assert_eq!(axis.triangle().to_bits(), value.to_bits());
        for delta in [-tick, tick] {
            let mut neighbor = axis;
            neighbor.advance(Step::new(delta).unwrap());
            assert_ne!(neighbor, axis);
            assert_eq!(
                neighbor.triangle().to_bits(),
                (value + slope * delta).to_bits()
            );
        }
    }
    guard.assert_empty();
}

#[test]
fn complete_cycle_has_exact_slopes_and_symmetry() {
    let guard = HeapProbe::start();
    let start = Phase::new(0.).unwrap();
    let mut forward = start;
    let mut reverse = start;
    let mut opposite = Phase::new(0.5).unwrap();
    let step = Step::new(1. / 4096.).unwrap();
    let back = Step::new(-1. / 4096.).unwrap();
    let mut height = 0_i32;
    for i in 0..4096 {
        let y = forward.triangle();
        assert!((-1.0..=1.0).contains(&y));
        assert_eq!(y.to_bits(), (f64::from(height) / 1024.).to_bits());
        assert_eq!((y + reverse.triangle()).to_bits(), 0);
        assert_eq!((y + opposite.triangle()).to_bits(), 0);
        height += if (1024..3072).contains(&i) { -1 } else { 1 };
        forward.advance(step);
        reverse.advance(back);
        opposite.advance(step);
    }
    assert_eq!(forward, start);
    assert_eq!(reverse, start);
    guard.assert_empty();
}

#[test]
fn repeating_pan_matches_indexed_distance_through_pauses_and_reversals() {
    const N: usize = 193;
    let guard = HeapProbe::start();
    // Start hard left. Count elapsed steps away from the nearest left
    // endpoint on a 64-frame cycle, independent of phase and gain APIs.
    let mut expected = [[0.; 2]; N];
    for (n, pair) in (0_i32..).zip(&mut expected) {
        let elapsed = n.min(75) - (n - 91).max(0);
        let index = elapsed.rem_euclid(64);
        let right = f64::from(index.min(64 - index)) / 32.;
        *pair = [1. - right, right];
    }
    let forward = Step::new(1. / 64.).unwrap();
    let hold = Step::new(0.).unwrap();
    let reverse = Step::new(-1. / 64.).unwrap();
    for split in 0..=N {
        let mut phase = Phase::new(0.75).unwrap();
        let mut left = [0.; N];
        let mut right = [0.; N];
        let mut scratch = [[0.; 2]; N];
        for range in [0..split, split..N] {
            let gains = &mut scratch[..range.len()];
            for (i, pair) in range.clone().zip(&mut *gains) {
                let position = 0.5 + 0.5 * phase.triangle();
                *pair = Crossfade::Linear.gains(position).unwrap();
                phase.advance(match i {
                    0..75 => forward,
                    75..91 => hold,
                    _ => reverse,
                });
            }
            add_mono_per_frame(
                &mut left[range.clone()],
                &mut right[range.clone()],
                &[1.; N][..range.len()],
                gains,
            )
            .unwrap();
        }
        for ((l, r), pair) in left.into_iter().zip(right).zip(expected) {
            assert_eq!([l, r].map(f64::to_bits), pair.map(f64::to_bits));
        }
    }
    guard.assert_empty();
}

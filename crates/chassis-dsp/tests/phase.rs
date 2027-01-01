//! Indexed references and linked periodic modulation across block boundaries.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    gain::Crossfade,
    phase::{Phase, PhaseError, Step},
    stereo::add_mono_per_frame,
};
use heap::HeapProbe;
use std::f64::consts::TAU;

#[test]
fn signed_wrap_pause_and_rate_changes_match_integer_positions() {
    let guard = HeapProbe::start();
    let mut phase = Phase::new(-2.125).unwrap();
    let mut position = -128_i32;
    for delta in [127, -31, 0, 512, -512, 1, -503] {
        let step = Step::new(f64::from(delta) / 1024.).unwrap();
        for _ in 0..1025 {
            let expected = f64::from(position.rem_euclid(1024)) / 1024.;
            assert_eq!(phase.turns().to_bits(), expected.to_bits());
            phase.advance(step);
            position += delta;
        }
    }
    phase.reset(23.75).unwrap();
    assert_eq!(phase, Phase::new(-0.25).unwrap());
    assert_eq!(Step::new(-0.5), Step::new(0.5));
    assert_eq!(Step::new(-0.), Step::new(0.));
    guard.assert_empty();
}

#[test]
fn smallest_steps_survive_rounded_readouts_and_full_width_skips() {
    let tick = 2_f64.powi(-64);
    let guard = HeapProbe::start();
    let forward = Step::new(tick).unwrap();
    let reverse = Step::new(-tick).unwrap();
    assert_eq!(Step::new(tick / 2.), Ok(forward));
    assert_eq!(Step::new(-tick / 2.), Ok(reverse));
    let mut phase = Phase::new(0.5).unwrap();
    let start = phase;
    phase.advance(forward);
    assert_ne!(phase, start);
    assert_eq!(phase.turns().to_bits(), start.turns().to_bits());
    for _ in 1..2048 {
        phase.advance(forward);
    }
    assert_eq!(phase.turns().to_bits(), 0.5_f64.next_up().to_bits());
    phase.advance_by(reverse, 2048);
    assert_eq!(phase, start);
    phase.reset(0.).unwrap();
    phase.advance_by(forward, u64::MAX);
    assert_eq!(phase, Phase::new(-tick).unwrap());
    assert_eq!(phase.turns().to_bits(), 1_f64.next_down().to_bits());
    phase.advance(forward);
    assert_eq!(phase.turns().to_bits(), 0);
    phase.advance_by(reverse, u64::MAX);
    assert_eq!(phase.turns().to_bits(), tick.to_bits());
    guard.assert_empty();
}

#[test]
fn long_run_matches_independent_one_hertz_reference_and_skips() {
    let guard = HeapProbe::start();
    for sign in [-1., 1.] {
        let step = Step::new(sign / 48_000.).unwrap();
        let mut phase = Phase::new(0.).unwrap();
        let mut skipped = phase;
        for i in 0_u32..=1_000_000 {
            let expected = (sign * f64::from(i % 48_000) / 48_000.).rem_euclid(1.);
            let distance = (phase.turns() - expected).abs();
            assert!(distance.min(1. - distance) < 3e-14);
            if i % 997 == 0 || i == 1_000_000 {
                skipped.reset(0.).unwrap();
                skipped.advance_by(step, u64::from(i));
                assert_eq!(skipped, phase);
            }
            phase.advance(step);
        }
    }
    guard.assert_empty();
}

#[test]
fn invalid_settings_never_move_the_phase() {
    let guard = HeapProbe::start();
    let mut phase = Phase::new(0.375).unwrap();
    let before = phase;
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(Phase::new(bad), Err(PhaseError::NonFinitePhase));
        assert_eq!(phase.reset(bad), Err(PhaseError::NonFinitePhase));
        assert_eq!(Step::new(bad), Err(PhaseError::InvalidRate));
        assert_eq!(phase, before);
    }
    for sign in [-1., 1.] {
        assert_eq!(
            Step::new(sign * 0.5_f64.next_up()),
            Err(PhaseError::InvalidRate)
        );
        assert_eq!(
            Step::new(sign * 2_f64.powi(-65).next_down()),
            Err(PhaseError::RateTooSmall)
        );
        assert_eq!(Phase::new(sign * f64::MAX), Phase::new(0.));
    }
    guard.assert_empty();
}

#[test]
fn periodic_pan_reads_once_before_advancing_for_both_channels() {
    let guard = HeapProbe::start();
    let step = Step::new(3. / 64.).unwrap();
    let mut expected = [[0.; 2]; 193];
    for (n, pair) in (0..).zip(&mut expected) {
        let angle = TAU * f64::from((16 + 3 * n) % 64) / 64.;
        let p = 0.5 + 0.5 * angle.sin();
        *pair = [1. - p, p];
    }
    for split in 0..=expected.len() {
        let mut phase = Phase::new(0.25).unwrap();
        let mut left = [0.; 193];
        let mut right = [0.; 193];
        let mut scratch = [[0.; 2]; 193];
        for range in [0..split, split..expected.len()] {
            let pairs = &mut scratch[..range.len()];
            for pair in &mut *pairs {
                let p = 0.5 + 0.5 * (TAU * phase.turns()).sin();
                *pair = Crossfade::Linear.gains(p).unwrap();
                phase.advance(step);
            }
            add_mono_per_frame(
                &mut left[range.clone()],
                &mut right[range.clone()],
                &[1.; 193][..range.len()],
                pairs,
            )
            .unwrap();
        }
        for ((l, r), pair) in left.into_iter().zip(right).zip(expected) {
            assert_eq!([l, r].map(f64::to_bits), pair.map(f64::to_bits));
        }
    }
    guard.assert_empty();
}

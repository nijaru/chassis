//! Short-gap reconstruction references and write boundaries.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::repair::{GapError, MAX_CUBIC_GAP, interpolate_cubic};
use core::f64::consts::TAU;

#[test]
fn reproduces_polynomials_through_degree_three() {
    for length in 1..=MAX_CUBIC_GAP {
        for power in 0..=3 {
            let original: [f64; 8] = core::array::from_fn(|i| {
                ((f64::from(u32::try_from(i).unwrap()) - 3.) / 4.).powi(power)
            });
            let mut pcm = original;
            pcm[2..2 + length].fill(f64::NAN);
            interpolate_cubic(&mut pcm[..length + 4], 2..2 + length).unwrap();
            for (x, y) in pcm.into_iter().zip(original) {
                assert!((x - y).abs() < 1e-14);
            }
        }
    }
}

#[test]
#[allow(clippy::float_cmp, reason = "untouched samples and exact silence")]
fn matches_scipy_without_reading_damage_or_touching_other_samples() {
    // SciPy 1.18.1 CubicSpline([-1,0,5,6], [.2,-.15,.75,.1])([1,2,3,4]).
    let expected = [
        -0.064_285_714_285_714_36,
        0.262_857_142_857_142_73,
        0.637_142_857_142_856_8,
        0.864_285_714_285_714_3,
    ];
    let left = [
        f64::from_bits(0x7ff8_0000_0000_0017),
        0.2,
        -0.15,
        f64::NAN,
        -4.,
        0.,
        f64::INFINITY,
        0.75,
        0.1,
        -0.,
    ];
    let mut stereo = [left, [0.25; 10]];
    let mut alternate = left;
    alternate[3..7].fill(100.);
    let probe = heap::HeapProbe::start();
    interpolate_cubic(&mut stereo[0], 3..7).unwrap();
    interpolate_cubic(&mut alternate, 3..7).unwrap();
    probe.assert_empty();
    assert_eq!(stereo[1], [0.25; 10]);
    assert_eq!(stereo[0].map(f64::to_bits), alternate.map(f64::to_bits));
    for (i, x) in stereo[0].iter().enumerate() {
        if (3..7).contains(&i) {
            assert!((x - expected[i - 3]).abs() < 1e-14);
        } else {
            assert_eq!(x.to_bits(), left[i].to_bits());
        }
    }
}

#[test]
fn rejected_gaps_leave_every_bit_unchanged() {
    let clean = [0.; 9];
    let check = |mut pcm: [f64; 9], gap, error| {
        let before = pcm.map(f64::to_bits);
        assert_eq!(interpolate_cubic(&mut pcm, gap), Err(error));
        assert_eq!(pcm.map(f64::to_bits), before);
    };
    let start = 5;
    for gap in [2..2, start..3, 2..7, 9..10, 0..usize::MAX] {
        check(clean, gap, GapError::InvalidRange);
    }
    for gap in [0..1, 1..3, 6..8, 7..9] {
        check(clean, gap, GapError::MissingContext);
    }
    for i in [0, 1, 6, 7] {
        let mut pcm = clean;
        pcm[i] = f64::NAN;
        check(pcm, 2..6, GapError::NonFiniteContext);
    }
    // First reconstructed sample fits; a later overshoot does not.
    let mut pcm = clean;
    pcm[1] = f64::MAX * 0.55;
    pcm[6] = pcm[1];
    check(pcm, 2..6, GapError::Overflow);
}

fn tone_errors(frequency: f64) -> [f64; 2] {
    let mut errors = [0.; 2];
    for phase in 0..64 {
        let original: [f64; 8] = core::array::from_fn(|i| {
            let time = f64::from(i32::try_from(i).unwrap() - 1) / 48_000.;
            (TAU * (frequency * time + f64::from(phase) / 64.)).sin()
        });
        let mut pcm = original;
        pcm[2..6].fill(0.);
        interpolate_cubic(&mut pcm, 2..6).unwrap();
        for (i, step) in (2..6).zip(1..) {
            let linear = original[1] + (original[6] - original[1]) * f64::from(step) / 5.;
            errors[0] += (linear - original[i]).powi(2);
            errors[1] += (pcm[i] - original[i]).powi(2);
        }
    }
    errors.map(|sum| (sum / 256.).sqrt())
}

#[test]
#[allow(clippy::float_cmp, reason = "untouched samples and exact silence")]
fn local_smoothness_matters_more_than_gap_length_alone() {
    let [linear, cubic] = tone_errors(1000.);
    assert!(cubic < 0.0005 && cubic < linear / 60.);
    let [linear, cubic] = tone_errors(16_000.);
    assert!(cubic > linear);
    let mut transient = [0., 0., 1., 0., 0.];
    interpolate_cubic(&mut transient, 2..3).unwrap();
    assert_eq!(transient, [0.; 5]);
    let mut plateau = [0., 1., 1., 1., 1., 1., 1., 0.];
    interpolate_cubic(&mut plateau, 2..6).unwrap();
    assert_eq!(plateau[3].to_bits(), 2_f64.to_bits());
}

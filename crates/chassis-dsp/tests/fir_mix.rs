//! Fixed band mixes compared with a separately rendered split.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    fir::{
        ComplementaryFir, Fir, FirError, blackman_low_pass, mix_complementary, sample_peak_gain,
    },
    response::from_impulse,
};
use heap::HeapProbe;

#[test]
fn fixed_mix_matches_weighted_bands_through_drain() {
    let mut designed = [0.; 65];
    blackman_low_pass(0.125, &mut designed).unwrap();
    let source: Vec<_> = (0..137)
        .map(|i| f64::from(i * 37 % 53 - 26) / 27.)
        .collect();
    for taps in [
        &[0.375][..],
        &[0.25, 0.5, 0.25],
        &[-0.1, 1.25, -0.1],
        &designed,
    ] {
        let mut split = ComplementaryFir::new(taps).unwrap();
        let mut input = source.clone();
        input.resize(source.len() + split.drain_samples(), 0.);
        let mut low = input.clone();
        let mut high = vec![0.; input.len()];
        split.process(&mut low, &mut high).unwrap();
        for gains in [
            [1., 0.],
            [0., 1.],
            [1., 1.],
            [0., 0.],
            [-0.6, -0.6],
            [1., -1.],
            [-0.35, 1.7],
        ] {
            let mut mixed = taps.to_vec();
            let guard = HeapProbe::start();
            assert_eq!(mix_complementary(&mut mixed, gains).unwrap(), split.delay());
            assert!(
                mixed
                    .iter()
                    .map(|x| x.to_bits())
                    .eq(mixed.iter().rev().map(|x| x.to_bits()))
            );
            guard.assert_empty();
            let mut fir = Fir::new(mixed.as_slice()).unwrap();
            assert_eq!(fir.drain_samples(), split.drain_samples());
            let mut actual = input.clone();
            for block in actual.chunks_mut(11) {
                fir.process(block);
            }
            for (i, &sample) in actual.iter().enumerate() {
                let expected = gains[0] * low[i] + gains[1] * high[i];
                assert!((sample - expected).abs() < 2e-15, "{gains:?} at {i}");
            }
        }
    }
}

#[test]
fn sign_matched_headroom_and_complex_response_include_cancellation() {
    let mut taps = [0.; 65];
    let d = blackman_low_pass(0.125, &mut taps).unwrap();
    for gains in [
        [1., 1.],
        [-1., -1.],
        [0., 0.],
        [0., 1.],
        [1., -1.],
        [0.8, 0.3],
    ] {
        let mut mixed = taps;
        mix_complementary(&mut mixed, gains).unwrap();
        let peak = sample_peak_gain(&mixed).unwrap();
        if gains[0].to_bits() == gains[1].to_bits() {
            assert_eq!(peak.to_bits(), gains[0].abs().to_bits());
            assert_eq!(mixed[d].to_bits(), gains[0].to_bits());
        }
        let mut split = ComplementaryFir::new(&taps).unwrap();
        let mut bands = [0.; 2];
        for &tap in mixed.iter().rev() {
            bands = split.process_sample(tap.signum());
        }
        let attained = gains[0] * bands[0] + gains[1] * bands[1];
        assert!((attained - peak).abs() < 1e-15);
        for f in [0., 0.071, 0.125, 0.317, 0.5] {
            let (lr, li) = from_impulse(&taps, f).unwrap();
            let (mr, mi) = from_impulse(&mixed, f).unwrap();
            let (di, dr) = (-core::f64::consts::TAU * 32. * f).sin_cos();
            let re = gains[0] * lr + gains[1] * (dr - lr);
            let im = gains[0] * li + gains[1] * (di - li);
            assert!((mr - re).hypot(mi - im) < 2e-14);
        }
    }
}

#[test]
fn finite_results_survive_extreme_gains_and_center_cancellation() {
    let max = f64::MAX;
    let tiny = f64::from_bits(1);
    let guard = HeapProbe::start();
    for (mut taps, gains, expected) in [
        ([0.25, 0.5, 0.25], [max, -max], [max / 2., 0., max / 2.]),
        ([0., 1., 0.], [tiny, max], [0., tiny, 0.]),
        // The gain difference rounds to 2, but the mean is not zero.
        (
            [0., 0.5, 0.],
            [1., -1_f64.next_down()],
            [0., f64::EPSILON / 4., 0.],
        ),
        ([0., 0., 0.], [max, tiny], [0., tiny, 0.]),
        ([max, -max, max], [max, max], [0., max, 0.]),
        ([0.25, 0.5, 0.25], [1., -1.], [0.5, 0., 0.5]),
    ] {
        mix_complementary(&mut taps, gains).unwrap();
        // Signed zero in the side taps does not change the response.
        for (x, y) in taps.into_iter().zip(expected) {
            assert_eq!((x + 0.).to_bits(), y.to_bits());
        }
    }
    guard.assert_empty();
}

#[test]
fn errors_leave_every_coefficient_bit_unchanged() {
    let guard = HeapProbe::start();
    let max = f64::MAX;
    let mut taps = [-0., 0.25, 0.5, 0.25, -0.];
    for len in [0, 2, 3] {
        let before = taps.map(f64::to_bits);
        let error = match len {
            0 => FirError::Empty,
            2 => FirError::EvenLength,
            _ => FirError::Asymmetric,
        };
        assert_eq!(mix_complementary(&mut taps[..len], [1., 0.]), Err(error));
        assert_eq!(taps.map(f64::to_bits), before);
    }
    for (mut coefficients, gains, error) in [
        (taps, [f64::NAN, 0.], FirError::NonFiniteGain),
        (taps, [0., f64::INFINITY], FirError::NonFiniteGain),
        ([0., 0., f64::NAN, 0., 0.], [0., 0.], FirError::NonFinite),
        ([0.25, max, 0.5, max, 0.25], [2., 0.], FirError::MixOverflow),
        ([0.25, 0., 2., 0., 0.25], [max, -max], FirError::MixOverflow),
    ] {
        let before = coefficients.map(f64::to_bits);
        assert_eq!(mix_complementary(&mut coefficients, gains), Err(error));
        assert_eq!(coefficients.map(f64::to_bits), before);
    }
    guard.assert_empty();
}

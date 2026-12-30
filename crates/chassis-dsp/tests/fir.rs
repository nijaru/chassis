//! Streaming FIR checked against full linear convolution and analytical responses.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    fir::{BandLengthMismatch, ComplementaryFir, Fir, FirError, blackman_low_pass},
    response::from_impulse,
};
use core::f64::consts::TAU;
use heap::HeapProbe;

// Scatter each input forward into the full output, including the tail.
fn convolve(input: &[f64], coefficients: &[f64]) -> Vec<f64> {
    let mut output = vec![0.; input.len() + coefficients.len() - 1];
    for (i, &sample) in input.iter().enumerate() {
        for (k, &weight) in coefficients.iter().enumerate() {
            output[i + k] += sample * weight;
        }
    }
    output
}

#[test]
fn priming_inside_drain_matches_explicit_zero_inputs() {
    let source = [0.7, -0.3, 1., -0.8, 0.125, -0.5];
    for taps in [&[0.25][..], &[0.1, 0.2, 0.4, 0.2, 0.1]] {
        let mut direct = Fir::new(taps).unwrap();
        let mut split = ComplementaryFir::new(taps).unwrap();
        let mut reference = split.clone();
        let drain = split.drain_samples();
        let guard = HeapProbe::start();
        for len in 0..=source.len() {
            for silent in (0..=drain + 1).chain([usize::MAX]) {
                reference.reset();
                for &x in &source[..len] {
                    let _ = reference.process_sample(x);
                }
                for _ in 0..silent.min(drain + 1) {
                    let _ = reference.process_sample(0.);
                }
                let _ = split.process_sample(8.);
                let _ = direct.process_sample(-7.);
                split.prime_with_trailing_silence(&source[..len], silent);
                direct.prime_with_trailing_silence(&source[..len], silent);
                for x in std::iter::repeat_n(0., drain).chain(source) {
                    let expected = reference.process_sample(x).map(f64::to_bits);
                    assert_eq!(split.process_sample(x).map(f64::to_bits), expected);
                    assert_eq!(direct.process_sample(x).to_bits(), expected[0]);
                }
            }
        }
        guard.assert_empty();
    }
}

#[test]
fn primed_filters_resume_bitwise_through_the_last_drain_sample() {
    let source: Vec<_> = (0..173)
        .map(|i| f64::from(i * 71 % 113 - 56) / 57.)
        .collect();
    let mut designed = [0.; 65];
    blackman_low_pass(0.137, &mut designed).unwrap();
    for taps in [&[0.125][..], &[0.25, 0.5, 0.25], &designed] {
        let mut split = ComplementaryFir::new(taps).unwrap();
        // Use a different, asymmetric filter on a second input stream.
        let mut direct = Fir::new(&[0.75, -0.1, 0.25, -0.125]).unwrap();
        let drain = direct.drain_samples().max(split.drain_samples());
        let mut left = source.clone();
        let mut right = source.clone();
        right.reverse();
        left.resize(source.len() + drain, 0.);
        right.resize(source.len() + drain, 0.);
        let reference: Vec<_> = left
            .iter()
            .zip(&right)
            .map(|(&x, &y)| {
                let [low, high] = split.process_sample(x);
                [low, high, direct.process_sample(y)].map(f64::to_bits)
            })
            .collect();
        let guard = HeapProbe::start();
        for start in 0..=source.len() {
            let _ = split.process_sample(-3.);
            let _ = direct.process_sample(7.);
            split.prime(&left[..start]);
            direct.prime(&right[..start]);
            for i in start..reference.len() {
                let [low, high] = split.process_sample(left[i]);
                assert_eq!(
                    [low, high, direct.process_sample(right[i])].map(f64::to_bits),
                    reference[i]
                );
            }
        }
        guard.assert_empty();
    }
}

#[test]
fn split_matches_two_independent_convolutions_and_delayed_dry() {
    let input: Vec<_> = (0..137)
        .map(|i| f64::from(i * 43 % 59 - 29) / 29.)
        .collect();
    for n in [5, 17, 65, 129] {
        let mut taps = vec![0.; n];
        let delay = blackman_low_pass(0.125, &mut taps).unwrap();
        let mut complement: Vec<_> = taps.iter().map(|x| -x).collect();
        complement[delay] += 1.;
        let low_reference = convolve(&input, &taps);
        let high_reference = convolve(&input, &complement);
        let mut split = ComplementaryFir::new(taps.as_slice()).unwrap();
        assert_eq!(split.delay(), delay);
        assert_eq!(split.drain_samples(), n - 1);
        for size in [1, 2, 7, 32, 64, 127, 512] {
            let mut low = vec![0.; low_reference.len()];
            low[..input.len()].copy_from_slice(&input);
            let mut high = vec![f64::NAN; low.len()];
            let guard = HeapProbe::start();
            split.reset();
            for (l, h) in low.chunks_mut(size).zip(high.chunks_mut(size)) {
                split.process(&mut [], &mut []).unwrap();
                split.process(l, h).unwrap();
            }
            for i in 0..low.len() {
                let dry = i
                    .checked_sub(delay)
                    .and_then(|j| input.get(j))
                    .copied()
                    .unwrap_or(0.);
                assert!((low[i] - low_reference[i]).abs() < 2e-15);
                assert!((high[i] - high_reference[i]).abs() < 2e-15);
                assert!((low[i] + high[i] - dry).abs() < 3e-16);
            }
            assert_eq!(split.process_sample(0.).map(f64::to_bits), [0; 2]);
            guard.assert_empty();
        }
    }
}

#[test]
fn split_impulse_has_complementary_polarity_and_transition() {
    let mut taps = [0.; 129];
    blackman_low_pass(0.125, &mut taps).unwrap();
    let mut split = ComplementaryFir::new(&taps).unwrap();
    let mut low = [0.; 129];
    let mut high = [0.; 129];
    low[0] = 1.;
    split.process(&mut low, &mut high).unwrap();
    for i in 0..129 {
        assert!((low[i] - taps[i]).abs() < 1e-15);
        let expected = if i == 64 { 1. - taps[i] } else { -taps[i] };
        assert!((high[i] - expected).abs() < 1e-15);
    }
    for (f, expected_low, tolerance) in [
        (0., 1., 1e-15),
        (0.0625, 1., 3e-5),
        (0.125, 0.5, 1e-5),
        (0.1875, 0., 4e-5),
        (0.5, 0., 1e-6),
    ] {
        // The 64-frame shift spans whole cycles at each probe frequency.
        let (l, li) = from_impulse(&low, f).unwrap();
        let (h, hi) = from_impulse(&high, f).unwrap();
        assert!((l - expected_low).hypot(li) < tolerance);
        assert!((h - (1. - expected_low)).hypot(hi) < tolerance);
    }
}

#[test]
fn split_rejects_bad_blocks_before_writes_and_preserves_channel_history() {
    let taps = [0.25, 0.5, 0.25];
    let mut left = ComplementaryFir::new(&taps).unwrap();
    let mut right = ComplementaryFir::new(&taps).unwrap();
    assert_eq!(
        left.process_sample(1.).map(f64::to_bits),
        [0.25, -0.25].map(f64::to_bits)
    );
    let mut uninterrupted = left.clone();
    let guard = HeapProbe::start();
    for (l, h) in [(2, 3), (3, 2), (0, 1), (1, 0)] {
        let mut low = [1., 2., 3.];
        let mut high = [-1., -2., -3.];
        assert_eq!(
            left.process(&mut low[..l], &mut high[..h]),
            Err(BandLengthMismatch { low: l, high: h })
        );
        assert_eq!(low.map(f64::to_bits), [1., 2., 3.].map(f64::to_bits));
        assert_eq!(high.map(f64::to_bits), [-1., -2., -3.].map(f64::to_bits));
    }
    let mut low = [0., 1.];
    let mut high = [0.; 2];
    left.process(&mut low, &mut high).unwrap();
    for (i, x) in [0., 1.].into_iter().enumerate() {
        assert_eq!(
            [low[i], high[i]].map(f64::to_bits),
            uninterrupted.process_sample(x).map(f64::to_bits)
        );
    }
    assert_eq!(right.process_sample(0.).map(f64::to_bits), [0; 2]);
    left.reset();
    assert_eq!(left.process_sample(0.).map(f64::to_bits), [0; 2]);
    assert_eq!(
        uninterrupted.process_sample(0.).map(f64::to_bits),
        [0.5, 0.5].map(f64::to_bits)
    );
    guard.assert_empty();
}

#[test]
fn split_requires_a_finite_whole_sample_center() {
    assert_eq!(ComplementaryFir::new(&[]).unwrap_err(), FirError::Empty);
    assert_eq!(
        ComplementaryFir::new(&[1., f64::NAN, 1.]).unwrap_err(),
        FirError::NonFinite
    );
    assert_eq!(
        ComplementaryFir::new(&[0.5, 0.5]).unwrap_err(),
        FirError::EvenLength
    );
    assert_eq!(
        ComplementaryFir::new(&[1., 0., 1_f64.next_up()]).unwrap_err(),
        FirError::Asymmetric
    );
    let mut single: ComplementaryFir<'static> = ComplementaryFir::new(vec![0.25]).unwrap();
    assert_eq!(single.delay(), 0);
    assert_eq!(single.drain_samples(), 0);
    assert_eq!(
        single.process_sample(-2.).map(f64::to_bits),
        [-0.5, -1.5].map(f64::to_bits)
    );
}

#[test]
fn irregular_blocks_and_drain_match_linear_convolution() {
    let input: Vec<_> = (0..97).map(|i| f64::from(i * 37 % 41 - 20) / 32.).collect();
    for len in [1, 2, 3, 6, 17, 64, 111] {
        // Small dyadic values make every product and sum exact in either order.
        let taps: Vec<_> = (0..len)
            .map(|k| f64::from(k * 13 % 23 - 11) / 16.)
            .collect();
        let expected = convolve(&input, &taps);
        let mut filter = Fir::new(taps.as_slice()).unwrap();
        assert_eq!(filter.drain_samples(), taps.len() - 1);
        for size in 1..=expected.len() {
            let mut actual = vec![0.; expected.len()];
            actual[..input.len()].copy_from_slice(&input);
            let guard = HeapProbe::start();
            filter.reset();
            for block in actual.chunks_mut(size) {
                filter.process(&mut []);
                filter.process(block);
            }
            assert_eq!(actual, expected);
            assert_eq!(filter.process_sample(0.).to_bits(), 0);
            guard.assert_empty();
        }
    }
}

#[test]
fn measured_impulse_and_complex_response_keep_leading_delay() {
    let taps = vec![0., 0., 1., 0., 0., 0.5];
    let original = taps.as_ptr();
    let mut filter: Fir<'static> = Fir::new(taps).unwrap();
    assert_eq!(filter.coefficients().as_ptr(), original);
    let mut impulse = [0.; 6];
    impulse[0] = 1.;
    let guard = HeapProbe::start();
    filter.process(&mut impulse);
    assert_eq!(&impulse[..], filter.coefficients());
    for f in [0., 0.013, 0.125, 0.25, 0.437, 0.5] {
        let measured = from_impulse(&impulse, f).unwrap();
        assert_eq!(Some(measured), from_impulse(filter.coefficients(), f));
        let (s1, c1) = (-TAU * f * 2.).sin_cos();
        let (s2, c2) = (-TAU * f * 5.).sin_cos();
        assert!((measured.0 - (c1 + 0.5 * c2)).hypot(measured.1 - (s1 + 0.5 * s2)) < 1e-14);
    }
    guard.assert_empty();
}

#[test]
fn shared_coefficients_keep_independent_histories_and_clone_state() {
    let taps = [0.25, -0.5, 0.125, 1.];
    let mut left = Fir::new(&taps).unwrap();
    let mut right = Fir::new(&taps).unwrap();
    assert_eq!(left.coefficients().as_ptr(), taps.as_ptr());
    left.process(&mut [0., 0., 0., 1., 2.]);
    let mut saved = left.clone();
    let guard = HeapProbe::start();
    assert_eq!(right.process_sample(0.).to_bits(), 0);
    left.reset();
    let mut silent = [0.; 3];
    left.process(&mut silent);
    assert_eq!(silent.map(f64::to_bits), [0; 3]);
    let mut tail = [0.; 3];
    saved.process(&mut tail);
    assert_eq!(tail.map(f64::to_bits), [-0.875, 1.25, 2.].map(f64::to_bits));
    assert_eq!(
        saved.process_sample(1.).to_bits(),
        left.process_sample(1.).to_bits()
    );
    guard.assert_empty();
}

#[test]
fn block_processing_preserves_scalar_bits_across_wrap_and_cancellation() {
    let mut designed = [0.; 65];
    blackman_low_pass(0.137, &mut designed).unwrap();
    let source: Vec<_> = (0..139)
        .map(|i| match i % 17 {
            0 => -0.,
            1..=5 => 1.,
            _ => f64::from(i * 37 % 101 - 50) / 51.,
        })
        .collect();
    for taps in [
        &[0.375][..],
        &[0.5, -0.7],
        &[0.3, 0.4, 0.3],
        &[1e20, 1., -1e20],
        &[1e20, 1., -2e20, 1., 1e20],
        &[0.3, -0.2, 0.1, 0.7],
        &designed,
    ] {
        let mut direct = Fir::new(taps).unwrap();
        let mut split = taps
            .iter()
            .eq(taps.iter().rev())
            .then(|| ComplementaryFir::new(taps).unwrap());
        let mut input = source.clone();
        input.resize(source.len() + direct.drain_samples(), 0.);
        for prefix in [0, 3, 113] {
            let mut scalar = Fir::new(taps).unwrap();
            scalar.prime(&source[..prefix]);
            let expected: Vec<_> = input
                .iter()
                .map(|&x| scalar.process_sample(x).to_bits())
                .collect();
            let bands = split.as_ref().map(|filter| {
                let mut scalar = filter.clone();
                scalar.prime(&source[..prefix]);
                input
                    .iter()
                    .map(|&x| scalar.process_sample(x).map(f64::to_bits))
                    .collect::<Vec<_>>()
            });
            for size in [1, 2, 3, 4, 5, 7, 8, 13, 32, 63, 128, 512] {
                let mut low = input.clone();
                let mut high = vec![f64::NAN; low.len()];
                let guard = HeapProbe::start();
                direct.prime(&source[..prefix]);
                for block in low.chunks_mut(size) {
                    direct.process(block);
                }
                assert!(low.iter().map(|x| x.to_bits()).eq(expected.iter().copied()));
                if let (Some(filter), Some(reference)) = (&mut split, &bands) {
                    low.copy_from_slice(&input);
                    filter.prime(&source[..prefix]);
                    for (l, h) in low.chunks_mut(size).zip(high.chunks_mut(size)) {
                        filter.process(l, h).unwrap();
                    }
                    for (i, &pair) in reference.iter().enumerate() {
                        assert_eq!([low[i], high[i]].map(f64::to_bits), pair);
                    }
                }
                guard.assert_empty();
            }
        }
    }
}

#[test]
fn compensation_recovers_a_small_term_between_opposite_products() {
    let mut filter = Fir::new(&[1e20, 1., -1e20]).unwrap();
    filter.process(&mut [1., 1.]);
    assert_eq!(filter.process_sample(1.).to_bits(), 1_f64.to_bits());
}

#[test]
fn setup_rejects_invalid_coefficients_but_allows_mute_and_single_tap() {
    assert_eq!(Fir::new(&[]).unwrap_err(), FirError::Empty);
    for invalid in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        assert_eq!(Fir::new(&[0., invalid]).unwrap_err(), FirError::NonFinite);
    }
    let guard = HeapProbe::start();
    let mut gain = Fir::new(&[-2.]).unwrap();
    let mut mute = Fir::new(&[0.]).unwrap();
    assert_eq!(gain.drain_samples(), 0);
    assert_eq!(gain.process_sample(0.75).to_bits(), (-1.5_f64).to_bits());
    assert_eq!(mute.process_sample(1.).to_bits(), 0);
    drop((gain, mute));
    guard.assert_empty();
}

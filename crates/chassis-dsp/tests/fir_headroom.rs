//! Sample peak gain checked against actual renders of bounded inputs.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::fir::{
    ComplementaryFir, Fir, FirError, blackman_low_pass, complementary_sample_peak_gains,
    sample_peak_gain,
};
use heap::HeapProbe;

#[test]
fn sign_matched_inputs_attain_each_preview_band_peak() {
    let mut taps = [0.; 65];
    let delay = blackman_low_pass(0.125, &mut taps).unwrap();
    let mut direct = Fir::new(&taps).unwrap();
    let mut split = ComplementaryFir::new(&taps).unwrap();
    let guard = HeapProbe::start();
    let gains = complementary_sample_peak_gains(&taps).unwrap();
    assert_eq!(
        sample_peak_gain(&taps).unwrap().to_bits(),
        gains[0].to_bits()
    );
    assert!((gains[0] - 1.567_188_392_351_454).abs() < 3e-15);
    assert!((gains[1] - 2.067_220_778_566_55).abs() < 3e-15);
    for (band, expected) in gains.into_iter().enumerate() {
        // Choose signs in reverse tap order. In the high band only the
        // center keeps its sign for this particular low-pass response.
        let mut input = [0.; 65];
        for (k, (&tap, x)) in taps.iter().zip(input.iter_mut().rev()).enumerate() {
            *x = if band == 1 && k != delay {
                -tap.signum()
            } else {
                tap.signum()
            };
        }
        direct.reset();
        split.reset();
        let mut filtered = input;
        let mut high = [0.; 65];
        direct.process(&mut filtered);
        split.process(&mut input, &mut high).unwrap();
        assert_eq!(filtered.map(f64::to_bits), input.map(f64::to_bits));
        assert!(([input[64], high[64]][band] - expected).abs() < 1e-15);
        assert!((input[64] + high[64] - 1.).abs() < 1e-15);
    }
    guard.assert_empty();
}

#[test]
fn all_sign_patterns_confirm_small_exact_responses() {
    for taps in [
        &[0.][..],
        &[1.],
        &[-2.],
        &[1., -1.],
        &[0., 0., 0.],
        &[0.25, -0.5, 0.25],
        &[0.125, 1.5, 0.125],
        &[0.125, -0.75, 0.5, 0.25],
    ] {
        let mut direct = Fir::new(taps).unwrap();
        let mut split = ComplementaryFir::new(taps).ok();
        let mut peaks = [0_f64; 2];
        for bits in 0..1_usize << taps.len() {
            let mut last = [0.; 2];
            for i in 0..taps.len() {
                let x = if bits & (1 << i) == 0 { -1. } else { 1. };
                last[0] = direct.process_sample(x);
                if let Some(filter) = &mut split {
                    last[1] = filter.process_sample(x)[1];
                }
            }
            for (peak, x) in peaks.iter_mut().zip(last) {
                *peak = peak.max(x.abs());
            }
        }
        assert_eq!(
            sample_peak_gain(taps).unwrap().to_bits(),
            peaks[0].to_bits()
        );
        if taps.len() % 2 == 1 {
            assert_eq!(
                complementary_sample_peak_gains(taps)
                    .unwrap()
                    .map(f64::to_bits),
                peaks.map(f64::to_bits)
            );
        }
    }
}

#[test]
fn small_side_taps_survive_identity_cancellation_and_large_sums_are_checked() {
    let guard = HeapProbe::start();
    let tiny = f64::from_bits(1);
    let gains = complementary_sample_peak_gains(&[tiny, 1., tiny]).unwrap();
    assert_eq!(gains.map(f64::to_bits), [1_f64.to_bits(), 2]);
    let small = f64::EPSILON / 2.;
    assert_eq!(
        sample_peak_gain(&[1., small, -small]).unwrap().to_bits(),
        1_f64.next_up().to_bits()
    );
    let large = f64::MAX / 2.;
    assert_eq!(
        sample_peak_gain(&[large, -large]).unwrap().to_bits(),
        f64::MAX.to_bits()
    );
    assert_eq!(
        complementary_sample_peak_gains(&[large, 0., large])
            .unwrap()
            .map(f64::to_bits),
        [f64::MAX.to_bits(); 2]
    );
    let overflow = [f64::MAX, 0., f64::MAX];
    assert_eq!(sample_peak_gain(&overflow), Err(FirError::GainOverflow));
    assert_eq!(
        complementary_sample_peak_gains(&overflow),
        Err(FirError::GainOverflow)
    );
    guard.assert_empty();
    // An unrepresentable gain for unit input doesn't forbid smaller inputs.
    assert!(Fir::new(&overflow).is_ok());
    assert!(ComplementaryFir::new(&overflow).is_ok());
}

#[test]
fn analysis_rejects_the_same_invalid_coefficients_as_preparation() {
    let guard = HeapProbe::start();
    for taps in [
        &[][..],
        &[f64::NAN],
        &[0., f64::INFINITY],
        &[f64::NEG_INFINITY],
    ] {
        assert_eq!(
            sample_peak_gain(taps).unwrap_err(),
            Fir::new(taps).unwrap_err()
        );
        assert_eq!(
            complementary_sample_peak_gains(taps).unwrap_err(),
            ComplementaryFir::new(taps).unwrap_err()
        );
    }
    for taps in [&[0., 0.][..], &[1., 0., 1_f64.next_up()]] {
        assert!(sample_peak_gain(taps).is_ok());
        assert_eq!(
            complementary_sample_peak_gains(taps).unwrap_err(),
            ComplementaryFir::new(taps).unwrap_err()
        );
    }
    guard.assert_empty();
}

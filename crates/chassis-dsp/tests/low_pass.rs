//! Independent coefficient, frequency and streaming references for FIR design.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    delay::DelayLine,
    fir::{DesignError, Fir, blackman_low_pass},
    response::{from_impulse, group_delay},
};
use core::f64::consts::{PI, TAU};
use heap::HeapProbe;

fn magnitude(taps: &[f64], frequency: f64) -> f64 {
    let (re, im) = from_impulse(taps, frequency).unwrap();
    re.hypot(im)
}

#[test]
fn independent_cosine_window_and_ideal_impulse_match() {
    for n in [5_u32, 7, 31, 65, 257] {
        for cutoff in [0.001, 0.125, 0.24321, 0.4375, 0.49999] {
            let mut reference = Vec::new();
            for i in 0..n {
                let k = f64::from(i) - f64::from(n / 2);
                let ideal = if i == n / 2 {
                    2. * cutoff
                } else {
                    (TAU * cutoff * k).sin() / (PI * k)
                };
                let angle = TAU * f64::from(i) / f64::from(n - 1);
                let window = 0.42 - 0.5 * angle.cos() + 0.08 * (2. * angle).cos();
                reference.push(ideal * window);
            }
            let sum = reference.iter().sum::<f64>();
            let mut taps = vec![f64::NAN; reference.len()];
            let probe = HeapProbe::start();
            let delay = blackman_low_pass(cutoff, &mut taps).unwrap();
            assert_eq!(delay, taps.len() / 2);
            for (&tap, expected) in taps.iter().zip(reference.iter()) {
                assert!((tap - expected / sum).abs() < 3e-15);
            }
            probe.assert_empty();
        }
    }
}

#[test]
fn extreme_cutoffs_stay_finite_symmetric_and_dc_normalized() {
    for n in [5, 33, 129, 4097] {
        let mut taps = vec![0.; n];
        for cutoff in [
            f64::from_bits(1),
            f64::MIN_POSITIVE,
            1e-12,
            0.25,
            0.5_f64.next_down(),
        ] {
            let probe = HeapProbe::start();
            let delay = blackman_low_pass(cutoff, &mut taps).unwrap();
            for (&a, &b) in taps.iter().zip(taps.iter().rev()) {
                assert!(a.is_finite());
                assert_eq!(a.to_bits(), b.to_bits());
                assert!(a.abs() <= taps[delay]);
            }
            assert_eq!(taps[0].abs().to_bits(), 0);
            assert!((magnitude(&taps, 0.) - 1.).abs() < 5e-16);
            if cutoff < 1e-10 {
                // The limiting Blackman window sums to 0.42 * (N - 1).
                let expected = 1. / (0.42 * f64::from(u32::try_from(n - 1).unwrap()));
                assert!((taps[delay] / expected - 1.).abs() < 1e-14);
            }
            probe.assert_empty();
        }
    }
}

#[test]
fn longer_design_narrows_the_transition_at_fixed_cutoff() {
    let mut short = [0.; 33];
    let mut long = [0.; 129];
    blackman_low_pass(0.125, &mut short).unwrap();
    blackman_low_pass(0.125, &mut long).unwrap();
    for (h, delay) in [(&short[..], 16.), (&long[..], 64.)] {
        for f in [0., 0.03125, 0.071, 0.125] {
            assert!((group_delay(h, f).unwrap() - delay).abs() < 1e-11);
        }
        assert!((magnitude(h, 0.125) - 0.5).abs() < 0.0002);
    }
    let below = 0.125 - 1. / 64.;
    let above = 0.125 + 1. / 64.;
    assert!(magnitude(&short, below) < 0.71);
    assert!(magnitude(&long, below) > 0.98);
    assert!(magnitude(&short, above) > 0.29);
    assert!(magnitude(&long, above) < 0.011);
    assert!((magnitude(&long, 0.0625) - 1.).abs() < 3e-5);
    assert!(magnitude(&long, 0.1875) < 4e-5);
}

#[test]
fn filtered_impulse_and_delayed_dry_path_share_a_center_not_a_drain() {
    let mut taps = [0.; 65];
    let delay = blackman_low_pass(0.125, &mut taps).unwrap();
    let mut wet = Fir::new(&taps).unwrap();
    let mut dry = DelayLine::<f64>::new(delay).unwrap();
    assert_eq!(wet.drain_samples(), 64);
    assert_eq!(dry.delay(), 32);
    let mut impulse = [0.; 77];
    impulse[11] = 1.;
    let mut aligned = impulse;
    let probe = HeapProbe::start();
    for block in impulse.chunks_mut(7) {
        wet.process(block);
    }
    dry.process(&mut aligned);
    assert_eq!(&impulse[11..76], &taps);
    let peak = impulse
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .unwrap()
        .0;
    assert_eq!(peak, 43);
    assert_eq!(aligned[peak].to_bits(), 1_f64.to_bits());
    assert_eq!(impulse[76].to_bits(), 0);
    probe.assert_empty();
}

#[test]
fn rejected_requests_leave_caller_storage_unchanged() {
    let mut taps = [7.; 9];
    let probe = HeapProbe::start();
    for len in [0, 1, 2, 3, 4, 6, 8] {
        assert_eq!(
            blackman_low_pass(0.125, &mut taps[..len]),
            Err(DesignError::TapCount)
        );
    }
    for bad in [
        -1.,
        -0.,
        0.,
        0.5,
        0.6,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        assert_eq!(blackman_low_pass(bad, &mut taps), Err(DesignError::Cutoff));
    }
    assert_eq!(taps.map(f64::to_bits), [7_f64.to_bits(); 9]);
    probe.assert_empty();
}

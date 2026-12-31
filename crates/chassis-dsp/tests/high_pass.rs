//! Step, steady-state and finite-capture checks for the one-pole high-pass.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    dynamics::Compressor,
    eq::{EqError, HighPass},
    response::from_impulse,
};
use heap::HeapProbe;
use std::f64::consts::{PI, TAU};

#[test]
fn step_matches_geometric_decay_on_both_sides_of_quarter_rate() {
    for cutoff in [1e-8, 20. / 48_000., 0.125, 0.25, 0.375, 0.499] {
        let mut filter = HighPass::new(cutoff).unwrap();
        let (s, c) = (PI * cutoff).sin_cos();
        let initial = c / (c + s);
        let pole = (c - s) / (c + s);
        for n in 0..8192 {
            let expected = initial * pole.powi(n);
            let actual = filter.process_sample(1.);
            assert!((actual - expected).abs() < 2e-12, "cutoff={cutoff} n={n}");
        }
    }
}

#[test]
fn biased_tones_follow_prewarped_analog_gain_and_phase() {
    // Reuse one coherent period to avoid accumulating generator phase error.
    const N: usize = 4096;
    let mut tone = vec![0.; N];
    let mut block = vec![0.; N];
    for cutoff_bin in [1, 16, 512, 1024, 1900, 2047] {
        let cutoff = f64::from(cutoff_bin) / 4096.;
        let mut filter = HighPass::new(cutoff).unwrap();
        for bin in [0, 1, 27, cutoff_bin, 1003, 2047, 2048] {
            let f = f64::from(bin) / 4096.;
            for (i, x) in (0_i32..).zip(&mut tone) {
                *x = 0.25 + (TAU * f64::from(i * bin % 4096) / 4096.).cos();
            }
            filter.reset();
            for _ in 0..7 {
                block.copy_from_slice(&tone);
                filter.process(&mut block);
            }
            // H(jw) = jw/(1 + jw) with normalized, prewarped frequency w.
            let w = (PI * f).tan() / (PI * cutoff).tan();
            let (re, im) = if bin == 2048 {
                (1., 0.)
            } else {
                (w * w / (1. + w * w), w / (1. + w * w))
            };
            let (qr, qi) = filter.response(f).unwrap();
            assert!((qr - re).hypot(qi - im) < 2e-12);
            for (i, &actual) in (0_i32..).zip(&block) {
                let (sin, cos) = (TAU * f64::from(i * bin % 4096) / 4096.).sin_cos();
                assert!((actual - (qr * cos - qi * sin)).abs() < 2e-12);
                let expected = re * cos - im * sin;
                assert!(
                    (actual - expected).abs() < 2e-12,
                    "cutoff bin={cutoff_bin} bin={bin} i={i} actual={actual} expected={expected}"
                );
            }
        }
    }
}

#[test]
fn low_cutoff_needs_a_long_capture_to_measure_dc_and_half_power() {
    let cutoff = 5. / 48_000.;
    let mut filter = HighPass::new(cutoff).unwrap();
    let mut impulse = vec![0.; 65536];
    impulse[0] = 1.;
    filter.process(&mut impulse);
    assert_eq!(filter.response(0.), Some((0., 0.)));
    assert!(from_impulse(&impulse[..128], 0.).unwrap().0 > 0.9);
    for f in [0., cutoff / 3., cutoff, 0.037, 0.25, 0.5] {
        let (re, im) = from_impulse(&impulse, f).unwrap();
        let (qr, qi) = filter.response(f).unwrap();
        assert!((qr - re).hypot(qi - im) < 1e-12);
    }
    assert!(from_impulse(&impulse, 0.).unwrap().0.abs() < 1e-12);
    let (re, im) = from_impulse(&impulse, cutoff).unwrap();
    assert!((re - 0.5).hypot(im - 0.5) < 1e-12);
    let (re, im) = from_impulse(&impulse, 0.5).unwrap();
    assert!((re - 1.).hypot(im) < 1e-12);
}

#[test]
fn near_endpoint_responses_follow_the_representable_pole_not_the_requested_cutoff() {
    // At the low cutoff the ideal pole is about 0.785 ulp below +1.
    // At the high cutoff it is about π ulps above −1. Round independently.
    let ulp = 2_f64.powi(-53);
    for (cutoff, pole) in [
        (2_f64.powi(-56), 1. - ulp),
        (0.5_f64.next_down(), -1. + 3. * ulp),
    ] {
        let filter = HighPass::new(cutoff).unwrap();
        let (re, im) = filter.response(cutoff).unwrap();
        assert!((re - 0.5).hypot(im - 0.5) > 0.01);
        // H = 1/(1 − i k cot(πf)), k = (1 − p)/(1 + p). At these
        // distances tan(πd) differs from πd by less than one ulp.
        for n in [1., 2., 4., 16., 64.] {
            let f = if pole > 0. {
                n * cutoff
            } else {
                0.5 - n * (0.5 - cutoff)
            };
            let cot = if pole > 0. {
                (PI * f).recip()
            } else {
                PI * (0.5 - f)
            };
            let ratio = (1. - pole) / (1. + pole) * cot;
            let expected = 1. / (1. + ratio * ratio);
            let (re, im) = filter.response(f).unwrap();
            assert!((re - expected).hypot(im - ratio * expected) < 5e-16);
        }
    }
}

#[test]
fn valid_and_invalid_queries_leave_live_history_unchanged() {
    let guard = HeapProbe::start();
    for cutoff in [1e-16, 0.01, 0.25, 0.49, 0.5_f64.next_down()] {
        let mut filter = HighPass::new(cutoff).unwrap();
        let cold = filter.response(0.127);
        filter.process(&mut [0.75, -1., 0.5]);
        let mut control = filter.clone();
        assert_eq!(filter.response(0.127), cold);
        assert_eq!(filter.response(-0.), Some((0., 0.)));
        assert_eq!(filter.response(0.5), Some((1., 0.)));
        for f in [
            f64::NAN,
            f64::NEG_INFINITY,
            f64::INFINITY,
            -f64::from_bits(1),
            0.5_f64.next_up(),
        ] {
            assert_eq!(filter.response(f), None);
        }
        for i in 0..=1024 {
            let (re, im) = filter.response(f64::from(i) / 2048.).unwrap();
            assert!((0.0..=1. + f64::EPSILON).contains(&re));
            assert!((0.0..=0.5 + f64::EPSILON).contains(&im));
            let x = f64::from(i % 13 - 6) / 8.;
            assert_eq!(
                filter.process_sample(x).to_bits(),
                control.process_sample(x).to_bits()
            );
        }
    }
    guard.assert_empty();
}

#[test]
fn blocks_clones_and_reset_match_scalar_history_without_heap_traffic() {
    let mut input = [0.; 257];
    for (i, x) in (0..).zip(&mut input) {
        *x = f64::from(i * 37 % 59 - 20) / 40.;
    }
    let guard = HeapProbe::start();
    let mut filter = HighPass::new(0.01).unwrap();
    let expected = input.map(|x| filter.process_sample(x).to_bits());
    for split in 0..=input.len() {
        filter.reset();
        let mut actual = input;
        filter.process(&mut actual[..split]);
        let mut copy = filter.clone();
        copy.process(&mut []);
        for block in actual[split..].chunks_mut(11) {
            copy.process(block);
        }
        assert_eq!(actual.map(f64::to_bits), expected);
    }
    guard.assert_empty();
}

#[test]
fn known_bias_avoids_a_false_detector_event_but_reset_retains_a_real_onset() {
    let mut filter = HighPass::new(5. / 48_000.).unwrap();
    let mut detector = Compressor::new(48_000., -24., 4., 0., 0.).unwrap();
    filter.prime_constant(0.25).unwrap();
    for _ in 0..128 {
        let key = filter.process_sample(0.25);
        assert_eq!(key.to_bits(), 0);
        assert_eq!(detector.next_gain(key).to_bits(), 1_f64.to_bits());
    }
    filter.reset();
    for _ in 0..128 {
        let key = filter.process_sample(0.25);
        assert!(key > 0.22);
        assert!(detector.next_gain(key) < 0.4);
    }
    assert!(detector.gain_reduction_db() > 8.);
}

#[test]
fn priming_replaces_live_history_and_only_the_change_drives_the_step() {
    let guard = HeapProbe::start();
    for cutoff in [5. / 48_000., 0.125, 0.375] {
        let mut filter = HighPass::new(cutoff).unwrap();
        let response = filter.response(0.1);
        for level in [f64::MAX, -f64::MAX, f64::from_bits(1), -0.25] {
            filter.prime_constant(level).unwrap();
            assert_eq!(filter.process_sample(level).abs().to_bits(), 0);
        }
        filter.process(&mut [0.5, -0.75, 1.]);
        filter.prime_constant(-0.25).unwrap();
        assert_eq!(filter.response(0.1), response);
        let (s, c) = (PI * cutoff).sin_cos();
        for n in 0..512 {
            let expected = 0.75 * c / (c + s) * ((c - s) / (c + s)).powi(n);
            assert!((filter.process_sample(0.5) - expected).abs() < 1e-13);
        }
    }
    guard.assert_empty();
}

#[test]
fn primed_offset_matches_unbiased_audio_at_every_split() {
    let mut signal = [0.; 129];
    for (i, x) in (0..).zip(&mut signal) {
        *x = f64::from(i * 17 % 31 - 15) / 64.;
    }
    let guard = HeapProbe::start();
    let mut filter = HighPass::new(0.003).unwrap();
    let expected = signal.map(|x| filter.process_sample(x).to_bits());
    for split in 0..=signal.len() {
        let mut actual = signal.map(|x| x + 0.5);
        filter.prime_constant(0.5).unwrap();
        filter.process(&mut actual[..split]);
        filter.process(&mut actual[split..]);
        assert_eq!(actual.map(f64::to_bits), expected);
    }
    guard.assert_empty();
}

#[test]
fn invalid_preceding_levels_preserve_both_history_samples_for_retry() {
    let guard = HeapProbe::start();
    let mut filter = HighPass::new(0.01).unwrap();
    filter.process(&mut [0.75, -0.125, 0.25]);
    let mut control = filter.clone();
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(filter.prime_constant(bad), Err(EqError::NonFiniteLevel));
        for x in [-0.5, 0., 0.125] {
            assert_eq!(
                filter.process_sample(x).to_bits(),
                control.process_sample(x).to_bits()
            );
        }
    }
    filter.prime_constant(0.125).unwrap();
    assert_eq!(filter.process_sample(0.125).to_bits(), 0);
    guard.assert_empty();
}

#[test]
fn reject_unstable_settings_and_recover_from_invalid_audio_by_reset() {
    let guard = HeapProbe::start();
    for cutoff in [
        f64::NAN,
        f64::NEG_INFINITY,
        -1.,
        0.,
        f64::from_bits(1),
        0.5,
        1.,
        f64::INFINITY,
    ] {
        assert_eq!(HighPass::new(cutoff).unwrap_err(), EqError::Cutoff);
    }
    for cutoff in [1e-16, 0.5_f64.next_down()] {
        let mut filter = HighPass::new(cutoff).unwrap();
        let initial = filter.process_sample(1.);
        assert!(initial > 0.);
        assert!(filter.process_sample(1.).abs() < initial);
        assert!(filter.process_sample(f64::NAN).is_nan());
        filter.reset();
        assert_eq!(filter.process_sample(1.).to_bits(), initial.to_bits());
    }
    guard.assert_empty();
}

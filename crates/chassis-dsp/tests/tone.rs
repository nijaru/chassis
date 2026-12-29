//! Coherent stimulus calibration, scheduling and steady-state gain checks.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    eq::PeakingEq,
    meter::{rms, sample_peak},
    tone::{CoherentTone, harmonics, transfer},
};
use heap::HeapProbe;
use std::f64::consts::TAU;

#[test]
fn reject_degenerate_bins_and_invalid_levels() {
    for (frames, cycles) in [
        (0, 1),
        (1, 1),
        (2, 1),
        (5, 0),
        (6, 3),
        (7, 4),
        (8, u32::MAX),
    ] {
        assert!(CoherentTone::new(frames, cycles, 1., 0.).is_none());
    }
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(CoherentTone::new(3, 1, bad, 0.).is_none());
        assert!(CoherentTone::new(3, 1, 1., bad).is_none());
    }
    assert!(CoherentTone::new(3, 1, -0.1, 0.).is_none());
    for peak in [0., 1.5, f64::MAX] {
        let mut wave = [f64::NAN; 4];
        CoherentTone::new(4, 1, peak, -1.75)
            .unwrap()
            .fill(0, &mut wave);
        assert_eq!(wave.as_slice(), [peak, 0., -peak, 0.]);
    }
}

#[test]
fn partitions_repeats_and_late_starts_are_bit_identical() {
    let mut full = [f64::NAN; 1020];
    let mut split = full;
    let probe = HeapProbe::start();
    for cycles in [1, 6, 84] {
        let tone = CoherentTone::new(170, cycles, 0.75, -0.137).unwrap();
        tone.fill(0, &mut full);
        let mut offset = 0;
        for n in [0, 1, 47, 170, 0, 3, 512, 287] {
            tone.fill(offset as u64, &mut split[offset..offset + n]);
            offset += n;
        }
        for (i, &sample) in full.iter().enumerate() {
            assert_eq!(sample.to_bits(), split[i].to_bits());
            assert_eq!(sample.to_bits(), full[i % 170].to_bits());
        }
        tone.fill(u64::MAX, &mut split);
        for (i, &sample) in split.iter().enumerate() {
            let at = (usize::try_from(u64::MAX % 170).unwrap() + i) % 170;
            assert_eq!(sample.to_bits(), full[at].to_bits());
        }
    }
    probe.assert_empty();
}

#[test]
fn largest_capture_and_offset_match_wide_integer_reference() {
    let frames = u32::MAX;
    let cycles = frames / 2;
    let start = u64::MAX - 1;
    let mut samples = [0.; 17];
    CoherentTone::new(frames, cycles, 1., -0.125)
        .unwrap()
        .fill(start, &mut samples);
    for (i, sample) in (0_u32..).zip(samples) {
        let phase = ((u128::from(start) + u128::from(i)) * u128::from(cycles)) % u128::from(frames);
        let turns = f64::from(u32::try_from(phase).unwrap()) / f64::from(frames);
        assert!((sample - (TAU * (turns - 0.125)).sin()).abs() < 2e-15);
    }
}

#[test]
fn calibrated_amplitude_phase_and_leakage_across_capture_bins() {
    for (frames, cycles, phase) in [
        (127_u32, 63, -0.13),
        (128, 1, 0.),
        (192, 24, 0.125),
        (257, 33, 0.41),
    ] {
        let mut wave = vec![0.; frames as usize];
        let peak = 0.8;
        CoherentTone::new(frames, cycles, peak, phase)
            .unwrap()
            .fill(0, &mut wave);
        assert!((rms(&wave) - peak / 2_f64.sqrt()).abs() < 1e-14);
        assert!(sample_peak(&wave) <= peak);
        for (n, &sample) in (0_u32..).zip(&wave) {
            let turns = f64::from((n * cycles) % frames) / f64::from(frames) + phase;
            assert!((sample - peak * (TAU * turns).sin()).abs() < 2e-15);
        }
        // Independent rectangular DFT, including DC and the last positive bin.
        for bin in 0..=frames / 2 {
            let mut re = 0.;
            let mut im = 0.;
            for (n, &sample) in (0_u32..).zip(&wave) {
                let angle = -TAU * f64::from((n * bin) % frames) / f64::from(frames);
                re += sample * angle.cos();
                im += sample * angle.sin();
            }
            let scale = 2. / f64::from(frames);
            if bin == cycles {
                let (sin, cos) = (TAU * phase).sin_cos();
                assert!((scale * re - peak * sin).hypot(scale * im + peak * cos) < 1e-14);
            } else {
                assert!(scale * re.hypot(im) < 1e-14);
            }
        }
    }
}

#[test]
fn settled_eq_transfer_matches_prepared_response() {
    let mut block = [0.; 960];
    let mut input = [0.; 960];
    for db in [-12., 12.] {
        for cycles in [12, 24, 47] {
            let mut eq = PeakingEq::new(48_000., 1_200., 4., db).unwrap();
            let tone = CoherentTone::new(960, cycles, 0.125, 0.17).unwrap();
            let (re, im) = eq.response(f64::from(cycles) / 960.).unwrap();
            let probe = HeapProbe::start();
            for period in 0..5 {
                tone.fill(period * 960, &mut input);
                block.copy_from_slice(&input);
                eq.process(&mut block);
            }
            let (a, b) = transfer(&input, &block, cycles).unwrap();
            assert!((a - re).hypot(b - im) < 1e-11);
            let measured = harmonics(&block, cycles, 10).unwrap();
            assert!((measured.fundamental_peak / 0.125 - re.hypot(im)).abs() < 1e-11);
            assert!((measured.fundamental_peak - rms(&block) * 2_f64.sqrt()).abs() < 1e-11);
            assert!(measured.thd < 1e-11);
            probe.assert_empty();
        }
    }
}

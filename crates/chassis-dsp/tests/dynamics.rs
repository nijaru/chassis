//! Independent compression curves, timing, linking and replay checks.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::dynamics::{Compressor, CompressorError};
use heap::HeapProbe;

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-11, "{actual} != {expected}");
}

#[test]
fn invalid_settings_are_not_clamped() {
    use CompressorError::*;
    for (i, error, low, high) in [
        (0, SampleRate, 8000., 384_000.),
        (1, Threshold, -120., 24.),
        (2, Ratio, 1., 100.),
        (3, Attack, 0., 60000.),
        (4, Release, 0., 60000.),
    ] {
        for value in [
            low - 1.,
            high + 1.,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            let mut settings = [48000., -12., 4., 10., 100.];
            settings[i] = value;
            let [sr, t, r, a, b] = settings;
            assert_eq!(Compressor::new(sr, t, r, a, b).unwrap_err(), error);
        }
    }
    Compressor::new(8000., -120., 1., 0., 0.).unwrap();
    Compressor::new(384_000., 24., 100., 60_000., 60_000.).unwrap();
}

#[test]
fn immediate_hard_knee_and_unity_ratio() {
    let mut c = Compressor::new(48000., -20., 4., 0., 0.).unwrap();
    for (input, output_db) in [(0.1, -20.), (-1., -15.), (0.01, -40.), (10., -10.)] {
        let output = c.process_sample(input);
        assert_eq!(output.signum(), input.signum());
        close(20. * output.abs().log10(), output_db);
    }
    assert_eq!(c.process_sample(0.), 0.);
    let mut bypass = Compressor::new(44100., -120., 1., 1., 2.).unwrap();
    let mut samples = [-0., -1., 0.1, f64::MAX];
    let bits = samples.map(f64::to_bits);
    bypass.process(&mut samples);
    assert_eq!(samples.map(f64::to_bits), bits);
}

#[test]
fn step_response_matches_continuous_time_at_sample_boundaries() {
    for rate in [44100, 48000, 96000] {
        let mut c = Compressor::new(f64::from(rate), -24., 4., 10., 20.).unwrap();
        let n = rate / 100;
        for k in 1..=n {
            let db = 20. * c.process_sample(1.).log10();
            close(db, -18. * (1. - (-f64::from(k) / f64::from(n)).exp()));
        }
        let initial = 18. * (1. - (-1_f64).exp());
        for k in 1..=2 * n {
            let db = 20. * (c.process_sample(0.01) / 0.01).log10();
            close(db, -initial * (-f64::from(k) / f64::from(2 * n)).exp());
        }
    }
}

#[test]
fn mono_partitions_preserve_release_through_silence() {
    let mut c = Compressor::new(48000., -20., 2., 0., 10.).unwrap();
    let mut samples = [0.; 482];
    samples[0] = 1.;
    samples[481] = -0.01;
    let mut split = samples;
    c.process(&mut samples);
    c.reset();
    for chunk in split.chunks_mut(31) {
        c.process(chunk);
    }
    assert_eq!(split, samples);
    close(
        20. * (samples[481] / -0.01).log10(),
        -10. * (-481_f64 / 480.).exp(),
    );
}

#[test]
fn stereo_links_once_per_frame_and_preserves_balance() {
    let mut stereo = Compressor::new(48000., -18., 3., 2., 50.).unwrap();
    let mut mono = stereo.clone();
    for frame in [[1., -0.125], [0.25, -2.], [0., 0.], [0.02, 0.01]] {
        let [l, r] = stereo.process_stereo(frame);
        let peak = frame[0].abs().max(frame[1].abs());
        close(l.abs().max(r.abs()), mono.process_sample(peak));
        close(l * frame[1], r * frame[0]);
    }
}

#[test]
fn replay_before_selection_matches_export_but_cold_start_does_not() {
    let mut source = [[0.05, -0.025]; 257];
    source[72] = [0.05, -1.];
    let mut full = source;
    let mut preview = source;
    let mut cold = source;
    let mut c = Compressor::new(48000., -20., 2., 0., 100.).unwrap();
    let mut independent = c.clone();
    let probe = HeapProbe::start();
    c.process_stereo_block(&mut full);
    c.reset();
    for frame in &mut preview[..73] {
        *frame = c.process_stereo(*frame);
    }
    c.process_stereo_block(&mut []);
    for chunk in preview[73..].chunks_mut(17) {
        c.process_stereo_block(chunk);
    }
    independent.process_stereo_block(&mut cold[73..]);
    probe.assert_empty();
    assert_eq!(preview, full);
    assert_eq!(cold[73], source[73]);
    assert!(preview[73][0] < 0.4 * cold[73][0]);
}

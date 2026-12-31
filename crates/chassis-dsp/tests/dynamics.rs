//! Independent compression curves, timing, linking and replay checks.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    dynamics::{Compressor, CompressorError},
    stereo::LengthMismatch,
};
use heap::HeapProbe;

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-11, "{actual} != {expected}");
}

#[test]
fn invalid_settings_are_not_clamped() {
    use CompressorError::*;
    for (i, error, low, high) in [
        (0, SampleRate, 1000., 768_000.),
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
    Compressor::new(1000., -120., 1., 0., 0.).unwrap();
    Compressor::new(768_000., 24., 100., 60_000., 60_000.).unwrap();
}

#[test]
#[allow(
    clippy::float_cmp,
    reason = "exact sign, zero or identical detector history"
)]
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
    assert_eq!(bypass.gain_reduction_db(), 0.);
}

#[test]
fn static_curve_matches_output_levels_and_instantaneous_detection() {
    for (threshold, ratio) in [(-120., 100.), (-24., 4.), (-12., 1.), (0., 2.5), (24., 10.)] {
        let mut c = Compressor::new(48_000., threshold, ratio, 0., 0.).unwrap();
        let probe = HeapProbe::start();
        for offset in [-60., -1., 0., 0.5, 12., 60.] {
            let input_db = threshold + offset;
            let output_db = if offset > 0. {
                threshold + offset / ratio
            } else {
                input_db
            };
            let target = c.target_reduction_db(input_db).unwrap();
            close(input_db - target, output_db);
            let sample = -10_f64.powf(input_db / 20.);
            let output = c.process_sample(sample);
            close(20. * output.abs().log10(), output_db);
            close(c.gain_reduction_db(), target);
        }
        probe.assert_empty();
    }
}

#[test]
fn static_curve_accepts_silence_and_extreme_finite_levels() {
    let c = Compressor::new(48_000., -120., 100., 5., 25.).unwrap();
    let probe = HeapProbe::start();
    assert_eq!(c.target_reduction_db(f64::NEG_INFINITY), Some(0.));
    assert_eq!(c.target_reduction_db(f64::MIN), Some(0.));
    let extreme = c.target_reduction_db(f64::MAX).unwrap();
    close(extreme / f64::MAX, 0.99);
    assert_eq!(c.target_reduction_db(f64::NAN), None);
    assert_eq!(c.target_reduction_db(f64::INFINITY), None);
    probe.assert_empty();
}

#[test]
fn static_queries_follow_edits_without_advancing_attack_or_release() {
    let mut c = Compressor::new(1_000., -20., 2., 4., 8.).unwrap();
    let mut uninterrupted = c.clone();
    let probe = HeapProbe::start();
    for (threshold, ratio, frames, expected) in [
        (-20., 2., 4, 10.),
        (-8., 2., 8, 4.),
        (-8., 1., 8, 0.),
        (-8., 4., 4, 6.),
    ] {
        let before = c.gain_reduction_db();
        for detector in [&mut c, &mut uninterrupted] {
            detector.set_threshold_db(threshold).unwrap();
            detector.set_ratio(ratio).unwrap();
        }
        assert_eq!(c.target_reduction_db(0.), Some(expected));
        assert_eq!(c.target_reduction_db(threshold), Some(0.));
        assert_eq!(c.target_reduction_db(f64::NEG_INFINITY), Some(0.));
        assert_eq!(c.target_reduction_db(f64::NAN), None);
        assert_eq!(c.gain_reduction_db().to_bits(), before.to_bits());
        for _ in 0..frames {
            assert_eq!(c.target_reduction_db(0.), Some(expected));
            assert_eq!(
                c.next_gain(-1.).to_bits(),
                uninterrupted.next_gain(-1.).to_bits()
            );
        }
        close(
            c.gain_reduction_db(),
            expected + (before - expected) * (-1_f64).exp(),
        );
    }
    c.reset();
    assert_eq!(c.target_reduction_db(0.), Some(6.));
    close(c.gain_reduction_db(), 0.);
    probe.assert_empty();
}

#[test]
fn step_response_matches_continuous_time_at_sample_boundaries() {
    for (rate, frames) in [
        (1000., 10),
        (1234.5678, 13),
        (44100., 441),
        (48000., 480),
        (96000., 960),
        (768_000., 7680),
    ] {
        let mut c = Compressor::new(rate, -24., 4., 10., 20.).unwrap();
        for k in 1..=frames {
            let db = 20. * c.process_sample(1.).log10();
            close(c.gain_reduction_db(), -db);
            close(db, -18. * (1. - (-f64::from(k) / (rate * 0.010)).exp()));
        }
        // At fractional rates the last attack sample may be past one time constant.
        let initial = 18. * (1. - (-f64::from(frames) / (rate * 0.010)).exp());
        for j in 1..=2 * frames {
            let db = 20. * (c.process_sample(0.01) / 0.01).log10();
            close(c.gain_reduction_db(), -db);
            close(db, -initial * (-f64::from(j) / (rate * 0.020)).exp());
        }
    }
}

#[test]
fn linked_reduction_tracks_silence_without_disturbing_audio() {
    let mut c = Compressor::new(48_000., -20., 2., 0., 10.).unwrap();
    assert_eq!(c.gain_reduction_db().to_bits(), 0);
    c.process_stereo([0., -1.]);
    let mut uninterrupted = c.clone();
    let mut reference = [[0.; 2]; 241];
    reference[240] = [0.01, -0.005];
    let mut observed = reference;
    uninterrupted.process_stereo_block(&mut reference);

    let probe = HeapProbe::start();
    close(c.gain_reduction_db(), 10.);
    for block in observed[..240].chunks_mut(17) {
        c.process_stereo_block(block);
        let reading = c.gain_reduction_db();
        assert_eq!(c.gain_reduction_db().to_bits(), reading.to_bits());
    }
    close(c.gain_reduction_db(), 10. * (-0.5_f64).exp());
    observed[240] = c.process_stereo(observed[240]);
    let final_db = uninterrupted.gain_reduction_db().to_bits();
    assert_eq!(c.gain_reduction_db().to_bits(), final_db);
    c.reset();
    assert_eq!(c.gain_reduction_db().to_bits(), 0);
    assert_eq!(uninterrupted.gain_reduction_db().to_bits(), final_db);
    probe.assert_empty();

    for (actual, expected) in observed.iter().zip(reference) {
        assert_eq!(actual.map(f64::to_bits), expected.map(f64::to_bits));
    }
}

#[test]
fn threshold_edit_changes_the_next_target_without_restarting_release() {
    // A right-channel peak sets 10 dB reduction. For the quiet left-led
    // frames the target changes from 0 to 3 dB halfway through one time constant.
    let quiet = [0.01, -0.005];
    let mut input = [quiet; 721];
    input[0] = [0.05, -1.];
    let mut cold = Compressor::new(48_000., -46., 2., 0., 10.).unwrap();
    let cold_frame = cold.process_stereo(quiet);
    for chunk in [1, 17, 240, 512] {
        let mut c = Compressor::new(48_000., -20., 2., 0., 10.).unwrap();
        let mut audio = input;
        let probe = HeapProbe::start();
        for block in audio[..241].chunks_mut(chunk) {
            c.process_stereo_block(block);
        }
        let before = c.gain_reduction_db().to_bits();
        c.set_threshold_db(-46.).unwrap();
        assert_eq!(c.gain_reduction_db().to_bits(), before);
        c.process(&mut []);
        c.process_stereo_block(&mut []);
        assert_eq!(c.gain_reduction_db().to_bits(), before);
        for block in audio[241..].chunks_mut(chunk) {
            c.process_stereo_block(block);
        }
        probe.assert_empty();

        assert!(audio[241][0] < cold_frame[0]);
        let at_edit = 10. * (-0.5_f64).exp();
        for (i, (dry, wet)) in (0..).zip(input.iter().zip(audio)) {
            let reduction = if i <= 240 {
                10. * (-f64::from(i) / 480.).exp()
            } else {
                3. + (at_edit - 3.) * (-f64::from(i - 240) / 480.).exp()
            };
            for lane in 0..2 {
                close(20. * (wet[lane] / dry[lane]).log10(), -reduction);
            }
        }
    }
}

#[test]
fn ratio_edits_release_on_loud_frames_then_attack_from_remaining_reduction() {
    // At 1 kHz the attack and release constants are four and eight frames.
    // The input stays at 0 dBFS throughout, including the 1:1 interval.
    for chunk in [1, 3, 8] {
        let mut stereo = Compressor::new(1000., -20., 2., 4., 8.).unwrap();
        let mut keyed = stereo.clone();
        let mut reduction = 0.;
        let probe = HeapProbe::start();
        for (ratio, threshold, frames, target, time) in [
            (2., -20., 4, 10., 4.),
            (1., -16., 8, 0., 8.),
            (4., -16., 4, 12., 4.),
            (2., -8., 8, 4., 8.),
        ] {
            for detector in [&mut stereo, &mut keyed] {
                let before = detector.gain_reduction_db().to_bits();
                detector.set_ratio(ratio).unwrap();
                detector.set_threshold_db(threshold).unwrap();
                detector.process_stereo_block(&mut []);
                assert_eq!(detector.gain_reduction_db().to_bits(), before);
            }
            let mut audio = [[0.25, -1.]; 8];
            for block in audio[..frames].chunks_mut(chunk) {
                stereo.process_stereo_block(block);
            }
            let initial = reduction;
            for (n, &[left, right]) in (1..).zip(&audio[..frames]) {
                reduction = target + (initial - target) * (-f64::from(n) / time).exp();
                let gain = keyed.next_stereo_gain([0., -1.]);
                close(keyed.gain_reduction_db(), reduction);
                close(-20. * gain.log10(), reduction);
                assert_eq!(left.to_bits(), (0.25 * gain).to_bits());
                assert_eq!(right.to_bits(), (-gain).to_bits());
            }
            close(stereo.gain_reduction_db(), reduction);
        }
        probe.assert_empty();
    }
}

#[test]
fn unity_release_finishes_and_reset_keeps_the_edited_ratio() {
    for release in [0., 8.] {
        let mut mono = Compressor::new(1000., -20., 2., 0., release).unwrap();
        close(-20. * mono.next_gain(-1.).log10(), 10.);
        let mut original = mono.clone();
        mono.set_ratio(1.).unwrap();
        close(-20. * original.next_gain(-1.).log10(), 10.);
        let mut audio = [-1.; 400];
        mono.process(&mut audio);
        if release == 0. {
            assert_eq!(audio[0].to_bits(), (-1_f64).to_bits());
        } else {
            close(-20. * (-audio[0]).log10(), 10. * (-1_f64 / release).exp());
        }
        assert_eq!(mono.gain_reduction_db().to_bits(), 0);
        assert_eq!(mono.next_gain(f64::MAX).to_bits(), 1_f64.to_bits());
        mono.set_ratio(100.).unwrap();
        assert_eq!(mono.next_gain(0.).to_bits(), 1_f64.to_bits());
        close(-20. * mono.next_gain(1.).log10(), 19.8);
        mono.reset();
        assert_eq!(mono.gain_reduction_db().to_bits(), 0);
        close(-20. * mono.next_gain(1.).log10(), 19.8);
    }
}

#[test]
fn rejected_ratio_preserves_settings_and_history() {
    let mut detector = Compressor::new(48_000., -20., 2., 1., 10.).unwrap();
    detector.process_sample(1.);
    detector.set_ratio(3.5).unwrap();
    let mut reference = detector.clone();
    let probe = HeapProbe::start();
    for bad in [
        1_f64.next_down(),
        100_f64.next_up(),
        f64::NAN,
        f64::NEG_INFINITY,
        f64::INFINITY,
    ] {
        assert_eq!(detector.set_ratio(bad), Err(CompressorError::Ratio));
        assert_eq!(
            detector.gain_reduction_db().to_bits(),
            reference.gain_reduction_db().to_bits()
        );
        for key in [0., 1.] {
            assert_eq!(
                detector.next_gain(key).to_bits(),
                reference.next_gain(key).to_bits()
            );
        }
    }
    probe.assert_empty();
}

#[test]
fn rejected_threshold_preserves_settings_and_history() {
    let mut c = Compressor::new(48_000., -18., 4., 5., 100.).unwrap();
    c.process_sample(1.);
    c.set_threshold_db(-30.).unwrap();
    let mut unchanged = c.clone();
    let probe = HeapProbe::start();
    for bad in [-121., 25., f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let before = c.gain_reduction_db().to_bits();
        assert_eq!(c.set_threshold_db(bad), Err(CompressorError::Threshold));
        assert_eq!(c.gain_reduction_db().to_bits(), before);
        // Quiet input exposes a history reset; loud input exposes a changed threshold.
        for x in [0.001, 1.] {
            assert_eq!(
                c.process_sample(x).to_bits(),
                unchanged.process_sample(x).to_bits()
            );
        }
    }
    probe.assert_empty();
}

#[test]
fn mono_edits_survive_reset_and_respect_unity_ratio() {
    let mut c = Compressor::new(48_000., -20., 2., 0., 100.).unwrap();
    let mut original = c.clone();
    c.set_threshold_db(24.).unwrap();
    close(c.process_sample(1.), 1.);
    close(20. * original.process_sample(1.).log10(), -10.);
    c.set_threshold_db(-120.).unwrap();
    close(20. * c.process_sample(1.).log10(), -60.);
    c.reset();
    close(c.process_sample(1e-7) / 1e-7, 1.);
    close(20. * c.process_sample(1.).log10(), -60.);

    let mut bypass = Compressor::new(48_000., 0., 1., 0., 0.).unwrap();
    bypass.set_threshold_db(-120.).unwrap();
    assert_eq!(bypass.process_sample(-1.).to_bits(), (-1_f64).to_bits());
}

#[test]
fn timing_edits_continue_from_active_attack_and_release() {
    for rate in [1_000., 1_234.567_8, 48_000., 768_000.] {
        let mut c = Compressor::new(rate, -20., 2., 4., 8.).unwrap();
        let probe = HeapProbe::start();
        let mut expected = 0.;
        for (key, target, ms, frames) in [
            (1., 10., 4., 3),
            (1., 10., 1.5, 5),
            (0., 0., 8., 2),
            (0., 0., 3.25, 7),
            (1., 10., 60_000., 2),
            (1., 10., 0., 1),
            (0., 0., 60_000., 3),
            (0., 0., 0., 1),
        ] {
            let before = c.gain_reduction_db().to_bits();
            if key == 0. {
                c.set_release_ms(ms).unwrap();
            } else {
                c.set_attack_ms(ms).unwrap();
            }
            assert_eq!(c.gain_reduction_db().to_bits(), before);
            assert_eq!(c.target_reduction_db(0.), Some(10.));
            for _ in 0..frames {
                let _ = c.next_gain(key);
            }
            expected = if ms == 0. {
                target
            } else {
                target + (expected - target) * (-1000. * f64::from(frames) / (rate * ms)).exp()
            };
            close(c.gain_reduction_db(), expected);
        }
        probe.assert_empty();
    }
}

#[test]
fn rejected_timing_edits_preserve_both_steps_and_history() {
    let mut c = Compressor::new(44_100.5, -24., 4., 2., 7.).unwrap();
    let probe = HeapProbe::start();
    c.set_attack_ms(0.75).unwrap();
    c.set_release_ms(11.).unwrap();
    let _ = c.next_gain(1.);
    let mut reference = c.clone();
    for bad in [
        -f64::MIN_POSITIVE,
        60_000_f64.next_up(),
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        assert_eq!(c.set_attack_ms(bad), Err(CompressorError::Attack));
        assert_eq!(c.set_release_ms(bad), Err(CompressorError::Release));
        assert_eq!(
            c.gain_reduction_db().to_bits(),
            reference.gain_reduction_db().to_bits()
        );
        for key in [0., 1., 0.01] {
            assert_eq!(
                c.next_gain(key).to_bits(),
                reference.next_gain(key).to_bits()
            );
        }
    }
    c.reset();
    let mut fresh = Compressor::new(44_100.5, -24., 4., 0.75, 11.).unwrap();
    for key in [1., 0., 1.] {
        assert_eq!(c.next_gain(key).to_bits(), fresh.next_gain(key).to_bits());
    }
    probe.assert_empty();
}

#[test]
fn timing_edits_are_independent_across_stereo_block_partitions() {
    let mut c = Compressor::new(1_000., -20., 2., 4., 8.).unwrap();
    let mut reference = c.clone();
    let probe = HeapProbe::start();
    for (i, frame) in [[-1., 0.1], [0.05, 0.01], [0.1, 1.], [0.02, 0.01]]
        .into_iter()
        .enumerate()
    {
        let mut block = [frame; 7];
        if i == 1 {
            c.set_attack_ms(2.).unwrap(); // Release still takes 8 ms.
            reference.set_attack_ms(2.).unwrap();
        }
        if i == 2 {
            c.set_release_ms(3.).unwrap(); // Attack still takes 2 ms.
            reference.set_release_ms(3.).unwrap();
        }
        let before = c.gain_reduction_db();
        let (target, time) = [(10., 4.), (0., 8.), (10., 2.), (0., 3.)][i];
        c.process_stereo_block(&mut block[..2]);
        c.process_stereo_block(&mut []);
        c.process_stereo_block(&mut block[2..]);
        for actual in block {
            assert_eq!(
                actual.map(f64::to_bits),
                reference.process_stereo(frame).map(f64::to_bits)
            );
        }
        close(
            c.gain_reduction_db(),
            target + (before - target) * (-7_f64 / time).exp(),
        );
    }
    probe.assert_empty();
}

#[test]
fn longest_times_still_advance_at_extreme_rates() {
    for rate in [1000., 768_000.] {
        let mut c = Compressor::new(rate, -120., 100., 60_000., 60_000.).unwrap();
        let [peak, gain] = c.process_stereo([f64::MAX, 1.]);
        assert!(peak.is_finite() && peak > 0.);
        assert!(gain > 0. && gain < 1.);
        let quiet = 1e-7;
        let released = c.process_sample(quiet) / quiet;
        assert!(released > gain && released < 1.);
    }
}

#[test]
#[allow(
    clippy::float_cmp,
    reason = "exact sign, zero or identical detector history"
)]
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
fn external_keys_share_history_across_silence_edits_and_self_detection() {
    let mut c = Compressor::new(48_000., -20., 2., 0., 10.).unwrap();
    let mut bypass = Compressor::new(48_000., -120., 1., 5., 10.).unwrap();
    let probe = HeapProbe::start();
    // No program audio yet. A negative mono key still primes the detector.
    close(c.next_gain(-1.), 10_f64.powf(-0.5));
    close(c.gain_reduction_db(), 10.);
    c.set_threshold_db(-30.).unwrap();
    close(c.gain_reduction_db(), 10.);
    // Switching to a right-only key uses the edited threshold immediately.
    let gain = c.next_stereo_gain([0., -1.]);
    close(c.gain_reduction_db(), 15.);
    let program = [2., -0.5];
    for sample in program {
        close(sample * gain, sample * 10_f64.powf(-0.75));
    }
    for i in 1..=240 {
        let reduction = 15. * (-f64::from(i) / 480.).exp();
        let gain = c.next_gain(0.);
        close(c.gain_reduction_db(), reduction);
        close(program[0] * gain, 2. * 10_f64.powf(-reduction / 20.));
    }
    // Self-detection resumes release rather than starting a new envelope.
    let reduction = 15. * (-241_f64 / 480.).exp();
    close(c.process_sample(0.01), 0.01 * 10_f64.powf(-reduction / 20.));
    close(c.gain_reduction_db(), reduction);
    close(
        c.next_stereo_gain([0., 0.]),
        10_f64.powf(-15. * (-242_f64 / 480.).exp() / 20.),
    );
    c.reset();
    close(c.next_gain(0.), 1.);
    close(c.next_stereo_gain([-1., 0.]), 10_f64.powf(-0.75));
    assert_eq!(bypass.next_gain(-1.).to_bits(), 1_f64.to_bits());
    assert_eq!(
        bypass.next_stereo_gain([0., f64::MAX]).to_bits(),
        1_f64.to_bits()
    );
    probe.assert_empty();
}

#[test]
fn matching_keys_reproduce_self_detection_across_partitions() {
    let mut input = [[0.05, -0.025]; 257];
    input[0] = [-1., 0.];
    input[72] = [0.125, -2.];
    input[90..110].fill([0.; 2]);
    let start = Compressor::new(48_000., -24., 4., 2., 10.).unwrap();
    let mut keyed = start.clone();
    let mut mono = start.clone();
    let mut self_mono = start.clone();
    let expected = input.map(|frame| {
        let [l, r]: [f64; 2] = frame;
        let key = if l.abs() > r.abs() { l } else { r };
        let gain = keyed.next_stereo_gain(frame);
        assert_eq!(gain.to_bits(), mono.next_gain(key).to_bits());
        assert_eq!(
            (key * gain).to_bits(),
            self_mono.process_sample(key).to_bits()
        );
        frame.map(|sample| sample * gain)
    });
    for chunk in [1, 17, 64, 257] {
        let mut linked = start.clone();
        let mut actual = input;
        for block in actual.chunks_mut(chunk) {
            linked.process_stereo_block(block);
        }
        for (wet, reference) in actual.iter().zip(expected) {
            assert_eq!(wet.map(f64::to_bits), reference.map(f64::to_bits));
        }
        assert_eq!(
            keyed.gain_reduction_db().to_bits(),
            linked.gain_reduction_db().to_bits()
        );
    }
}

#[test]
fn planar_blocks_match_packed_and_frame_processing_across_edits() {
    let mut left = [0.02; 37];
    let mut right = [-0.01; 37];
    right[0] = -1.;
    left[13] = 0.75;
    left[14..20].fill(-0.);
    right[14..20].fill(0.);
    right[32] = 2.;
    let dry: [_; 37] = std::array::from_fn(|i| [left[i], right[i]]);
    let mut packed = dry;
    let mut planar = Compressor::new(48_000., -24., 4., 2., 10.).unwrap();
    let mut blocks = planar.clone();
    let mut frames = planar.clone();
    let probe = HeapProbe::start();
    let mut start = 0;
    for end in [0, 1, 13, 14, 20, 32, 37] {
        if start == 13 {
            for c in [&mut planar, &mut blocks, &mut frames] {
                c.set_ratio(1.).unwrap();
            }
        } else if start == 20 {
            for c in [&mut planar, &mut blocks, &mut frames] {
                c.set_ratio(3.).unwrap();
                c.set_threshold_db(-36.).unwrap();
            }
        }
        planar
            .process_stereo_planar(&mut left[start..end], &mut right[start..end])
            .unwrap();
        planar.process_stereo_planar(&mut [], &mut []).unwrap();
        blocks.process_stereo_block(&mut packed[start..end]);
        for i in start..end {
            let expected = frames.process_stereo(dry[i]).map(f64::to_bits);
            assert_eq!(packed[i].map(f64::to_bits), expected);
            assert_eq!([left[i], right[i]].map(f64::to_bits), expected);
        }
        let expected = frames.gain_reduction_db().to_bits();
        assert_eq!(planar.gain_reduction_db().to_bits(), expected);
        assert_eq!(blocks.gain_reduction_db().to_bits(), expected);
        start = end;
    }
    probe.assert_empty();
}

#[test]
fn planar_length_rejection_leaves_both_lanes_and_detector_retryable() {
    let mut c = Compressor::new(48_000., -20., 2., 1., 10.).unwrap();
    c.process_stereo([0., -1.]);
    let mut reference = c.clone();
    let probe = HeapProbe::start();
    for (l, r) in [(3, 2), (2, 3), (0, 3), (3, 0)] {
        let mut left = [0.01, 1., -0.];
        let mut right = [-0.5, 0., 0.02];
        let dry = [left, right];
        assert_eq!(
            c.process_stereo_planar(&mut left[..l], &mut right[..r]),
            Err(LengthMismatch {
                first: l,
                second: r
            })
        );
        assert_eq!(left.map(f64::to_bits), dry[0].map(f64::to_bits));
        assert_eq!(right.map(f64::to_bits), dry[1].map(f64::to_bits));
        assert_eq!(
            c.gain_reduction_db().to_bits(),
            reference.gain_reduction_db().to_bits()
        );
        c.process_stereo_planar(&mut left, &mut right).unwrap();
        for i in 0..3 {
            let expected = reference.process_stereo([dry[0][i], dry[1][i]]);
            assert_eq!(
                [left[i], right[i]].map(f64::to_bits),
                expected.map(f64::to_bits)
            );
        }
    }
    probe.assert_empty();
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
#[allow(
    clippy::float_cmp,
    reason = "exact sign, zero or identical detector history"
)]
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

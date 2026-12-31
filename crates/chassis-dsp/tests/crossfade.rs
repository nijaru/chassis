//! Gain laws, actual mix energy and linked transitions.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    gain::{Crossfade, mix, mix_per_frame},
    meter::{rms, sample_peak},
    smooth::LinearRamp,
};
use heap::HeapProbe;
use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2};

const LAWS: [Crossfade; 2] = [Crossfade::Linear, Crossfade::EqualPower];

#[test]
fn endpoints_midpoint_and_invalid_positions() {
    let guard = HeapProbe::start();
    for law in LAWS {
        for p in [0., -0.] {
            assert_eq!(
                law.gains(p).unwrap().map(f64::to_bits),
                [1_f64.to_bits(), 0]
            );
        }
        assert_eq!(
            law.gains(1.).unwrap().map(f64::to_bits),
            [0, 1_f64.to_bits()]
        );
        for bad in [
            -f64::from_bits(1),
            1_f64.next_up(),
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert_eq!(law.gains(bad), None);
        }
    }
    assert_eq!(Crossfade::Linear.gains(0.5), Some([0.5; 2]));
    assert_eq!(Crossfade::EqualPower.gains(0.5), Some([FRAC_1_SQRT_2; 2]));
    guard.assert_empty();
}

#[test]
fn laws_match_independent_weights_and_reverse_across_the_grid() {
    let guard = HeapProbe::start();
    for law in LAWS {
        let mut previous = [1., 0.];
        for i in 0..=4096 {
            let p = f64::from(i) / 4096.;
            let [a, b] = law.gains(p).unwrap();
            assert!(a <= previous[0] && b >= previous[1]);
            previous = [a, b];
            assert_eq!(law.gains(1. - p), Some([b, a]));
            match law {
                Crossfade::Linear => {
                    assert_eq!((a + b).to_bits(), 1_f64.to_bits());
                    assert_eq!(b.to_bits(), p.to_bits());
                }
                Crossfade::EqualPower => {
                    assert!((a * a + b * b - 1.).abs() < 5e-16);
                    assert!((a - (FRAC_PI_2 * p).cos()).abs() < 4e-16);
                    assert!((b - (FRAC_PI_2 * p).sin()).abs() < 4e-16);
                }
            }
        }
        let near_end = 1_f64.next_down();
        let [quiet, loud] = law.gains(near_end).unwrap();
        assert_eq!(law.gains(1. - near_end), Some([loud, quiet]));
        let slope = match law {
            Crossfade::Linear => 1.,
            Crossfade::EqualPower => FRAC_PI_2,
        };
        assert!((quiet / (1. - near_end) - slope).abs() < 1e-15);
        assert!(law.gains(f64::from_bits(1)).unwrap()[1] > 0.);
    }
    guard.assert_empty();
}

#[test]
fn measured_midpoint_power_depends_on_correlation() {
    let x = [1., -1., 1., -1.];
    let guard = HeapProbe::start();
    for (y, linear_power, equal_power) in [
        (x, 1., 2.),
        (x.map(|v| -v), 0., 0.),
        ([1., 1., -1., -1.], 0.5, 1.),
    ] {
        for (law, power) in LAWS.into_iter().zip([linear_power, equal_power]) {
            let mut mixed = x;
            mix(&mut mixed, &y, law.gains(0.5).unwrap()).unwrap();
            assert!((rms(&mixed).powi(2) - power).abs() < 1e-15);
            if power == 0. {
                assert_eq!(sample_peak(&mixed).to_bits(), 0);
            } else if law == Crossfade::EqualPower {
                assert!((sample_peak(&mixed) - 2_f64.sqrt()).abs() < 1e-15);
            }
        }
    }
    guard.assert_empty();
}

#[test]
fn live_stereo_fade_reaches_the_other_source_across_every_split() {
    let guard = HeapProbe::start();
    for law in LAWS {
        let from = [0.75, -0.5];
        let to = [-0.125, 0.25];
        let mut reference = [[0.; 2]; 133];
        for (i, frame) in (1..).zip(&mut reference) {
            let [a, b] = law.gains(f64::from(i.min(128)) / 128.).unwrap();
            *frame = std::array::from_fn(|ch| a * from[ch] + b * to[ch]);
        }
        for split in 0..=reference.len() {
            let mut position = LinearRamp::new(0.).unwrap();
            position.set_target(1., 128).unwrap();
            let mut audio = from.map(|x| [x; 133]);
            let incoming = to.map(|x| [x; 133]);
            let mut scratch = [[0.; 2]; 133];
            for range in [0..split, split..reference.len()] {
                let gains = &mut scratch[..range.len()];
                for pair in &mut *gains {
                    *pair = law.gains(position.advance()).unwrap();
                }
                for (out, other) in audio.iter_mut().zip(&incoming) {
                    mix_per_frame(&mut out[range.clone()], &other[range.clone()], gains).unwrap();
                }
            }
            for (ch, channel) in audio.iter().enumerate() {
                for (&actual, expected) in channel.iter().zip(reference) {
                    assert_eq!(actual.to_bits(), expected[ch].to_bits());
                }
                assert_eq!(channel[127].to_bits(), to[ch].to_bits());
            }
        }
    }
    guard.assert_empty();
}

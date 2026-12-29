//! Observed step crossings, settling and analytical compressor time checks.

#[path = "../../test-support/heap.rs"]
mod heap;

use chassis_dsp::{
    dynamics::Compressor,
    response::{
        Settling::{FromFrame, NotObserved},
        StepCrossing::{NotReached, Reached},
        settling, step_crossing,
    },
};
use heap::HeapProbe;

#[test]
fn settling_requires_an_uninterrupted_suffix_including_both_edges() {
    let readings = [-5_f32, -4., -4.25, -3.5, -3., -4.5, -3.5, -4.];
    let probe = HeapProbe::start();
    assert_eq!(settling(&readings[..4], -4., 0.5, 3), Some(FromFrame(2)));
    assert_eq!(settling(&readings[..5], -4., 0.5, 1), Some(NotObserved));
    assert_eq!(settling(&readings, -4., 0.5, 2), Some(FromFrame(6)));
    assert_eq!(settling(&readings, -4., 0.5, 4), Some(NotObserved));
    assert_eq!(settling(&readings, -4., 0., 1), Some(FromFrame(8)));
    assert_eq!(settling(&readings, -4., 1., 8), Some(FromFrame(1)));
    assert_eq!(settling(&readings, -4., 1., usize::MAX), Some(NotObserved));
    assert_eq!(settling::<f64>(&[], 0., 0., 1), Some(NotObserved));
    probe.assert_empty();
}

#[test]
fn settling_validates_the_entire_capture_even_when_too_short() {
    let probe = HeapProbe::start();
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(settling(&[bad, 0., 0.], 0., 0., 2), None);
        assert_eq!(settling(&[0., bad], 0., 0., 3), None);
        assert_eq!(settling(&[0.], bad, 0., 1), None);
        assert_eq!(settling(&[0.], 0., bad, 1), None);
    }
    assert_eq!(settling(&[0.], 0., -0.1, 1), None);
    assert_eq!(settling(&[0.], 0., 0., 0), None);
    assert_eq!(
        settling(&[f64::MIN], f64::MAX, f64::MAX, 1),
        Some(NotObserved)
    );
    probe.assert_empty();
}

#[test]
fn first_crossing_counts_equality_or_overshoot_not_settling() {
    let probe = HeapProbe::start();
    let rising = [-9_f32, -8., -7., -4., -6., 1.];
    assert_eq!(step_crossing(&rising, -8., 0., 0.5), Some(Reached(4)));
    assert_eq!(step_crossing(&rising, -8., 0., 1.), Some(Reached(6)));
    let falling = [11., 7., 5., 9., 6.];
    assert_eq!(step_crossing(&falling, 10., 2., 0.5), Some(Reached(3)));
    assert_eq!(step_crossing(&falling, 10., 2., 1.), Some(NotReached));
    assert_eq!(step_crossing::<f64>(&[], 0., 8., 0.25), Some(NotReached));
    probe.assert_empty();
}

#[test]
fn invalid_inputs_are_distinct_from_a_short_capture() {
    let probe = HeapProbe::start();
    assert_eq!(step_crossing(&[1.], -0., 0., 0.5), None);
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(step_crossing(&[1.], bad, 1., 0.5), None);
        assert_eq!(step_crossing(&[1.], 0., bad, 0.5), None);
        assert_eq!(step_crossing(&[1., bad], 0., 1., 0.5), None);
        assert_eq!(step_crossing(&[1.], 0., 1., bad), None);
    }
    for bad in [-0.1, 0., 1_f64.next_up()] {
        assert_eq!(step_crossing(&[1.], 0., 1., bad), None);
    }
    probe.assert_empty();
}

#[test]
fn finite_extremes_and_rounding_do_not_count_an_unchanged_reading() {
    for sign in [-1., 1.] {
        let end = sign * f64::MAX;
        assert_eq!(step_crossing(&[-end, 0.], -end, end, 0.5), Some(Reached(2)));
        assert_eq!(step_crossing(&[0., sign], -end, sign, 1.), Some(Reached(2)));
        let next = sign * 1_f64.next_up();
        assert_eq!(
            step_crossing(&[sign, next], sign, next, 0.25),
            Some(Reached(2))
        );
    }
}

#[test]
fn observed_attack_and_release_match_first_analytical_boundary() {
    for rate in [1_234.567_8, 48_000.] {
        for ms in [0., 3.5, 10.] {
            for attack in [true, false] {
                let mut c =
                    Compressor::new(rate, -20., 2., if attack { ms } else { 0. }, ms).unwrap();
                let (initial, target, key) = if attack {
                    (0., 10., 1.)
                } else {
                    let _ = c.next_gain(1.);
                    (10., 0., 0.)
                };
                let mut capture = [0.; 1200];
                for reading in &mut capture {
                    let _ = c.next_gain(key);
                    *reading = c.gain_reduction_db();
                }
                let probe = HeapProbe::start();
                for fraction in [0.1_f64, 0.5, 0.9] {
                    let elapsed = -(1. - fraction).ln() * ms * rate / 1000.;
                    let Some(Reached(frames)) = step_crossing(&capture, initial, target, fraction)
                    else {
                        panic!("expected a crossing");
                    };
                    if ms == 0. {
                        assert_eq!(frames, 1);
                    } else {
                        let boundary = f64::from(u32::try_from(frames).unwrap());
                        assert!(boundary - 1. < elapsed && elapsed <= boundary);
                    }
                    // Here the ideal trajectory is monotonic. Every sample
                    // after the crossing must remain inside the residual band.
                    let tolerance = 10. * (1. - fraction);
                    let run = capture.len() - frames + 1;
                    assert_eq!(
                        settling(&capture, target, tolerance, run),
                        Some(FromFrame(frames))
                    );
                    assert_eq!(
                        settling(&capture, target, tolerance, run + 1),
                        Some(NotObserved)
                    );
                    assert_eq!(
                        step_crossing(&capture[..frames - 1], initial, target, fraction),
                        Some(NotReached)
                    );
                }
                probe.assert_empty();
            }
        }
    }
}
